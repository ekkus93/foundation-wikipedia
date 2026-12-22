//! `wiki-pack import`, `wiki-pack build` and the older
//! `wiki-pack build-public-dump-pack` (PACK-004, SRC-003): build a custom
//! pack of selected articles from a checksum-pinned public dump member,
//! rendered by the free public Action API at exactly the dump's revisions.
//! Every image an article shows is downloaded from Wikimedia's media hosts,
//! checked and included with its licence (PACK-003); the build fails if one
//! cannot be. The pipeline is `wiki_pack_builder::pack_build`, shared with
//! the desktop Pack Builder.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wiki_pack_builder::build_output::BuildOutput;
use wiki_pack_builder::dump_categories::DumpCategoryTables;
use wiki_pack_builder::map_render::NaturalEarth;
use wiki_pack_builder::osm_extract::{OsmSource, PbfFile};
use wiki_pack_builder::pack_build::{
    build_pack, BuildProgress, BuildReport, DumpSource, MapSources, PackDefinition,
    DEFINITION_SCHEMA,
};
use wiki_source::online_curl::CurlTransport;

const MAX_TITLES_FILE_BYTES: u64 = 64 * 1024;

pub const USAGE: &str = "       wiki-pack build-public-dump-pack [--natural-earth <dir> [--osm <extract.osm.pbf>]...] <project> <language> <generation> <SHA256SUMS-sha256> <member.xml.bz2> <member-sha256> <titles.txt> <pack-id> <definition-id> <new-work-dir> <new-output-folder>";
pub const IMPORT_USAGE: &str =
    "       wiki-pack import <definition.json> <downloaded-member.xml.bz2> <source-dir> [<downloaded-tables-dir>]";
pub const BUILD_USAGE: &str = "       wiki-pack build [--json] [--natural-earth <dir> [--osm <extract.osm.pbf>]...] <definition.json> <source-dir> <new-work-dir> <new-output-folder>";

fn digest(value: &str, name: &str) -> Result<String, String> {
    if value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(value.to_owned())
    } else {
        Err(format!("{name} must be 64 lowercase hex digits"))
    }
}

fn read_titles(path: &PathBuf) -> Result<Vec<String>, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("titles file: {e}"))?
        .len();
    if size > MAX_TITLES_FILE_BYTES {
        return Err("titles file is too large".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("titles file: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "titles file is not UTF-8")?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect())
}

fn utf8(args: &[OsString]) -> Result<Vec<&str>, String> {
    args.iter()
        .map(|value| value.to_str())
        .collect::<Option<_>>()
        .ok_or_else(|| "arguments must be UTF-8".to_owned())
}

/// Leading `--natural-earth <dir>` and `--osm <file>` options.
fn map_options(
    fields: &mut Vec<&str>,
    usage: &str,
) -> Result<(Option<NaturalEarth>, Vec<PbfFile>), String> {
    // Interactive maps are drawn from the pinned Natural Earth files and,
    // for street detail and Wikidata outlines, OpenStreetMap extracts
    // (PACK-003); without Natural Earth they stay online-only notes.
    let mut base_map = None;
    let mut extracts = Vec::new();
    loop {
        match fields.first() {
            Some(&"--natural-earth") => {
                let dir = fields
                    .get(1)
                    .ok_or(format!("--natural-earth needs a directory\n{usage}"))?;
                eprintln!("Loading the Natural Earth base map from {dir}…");
                base_map = Some(NaturalEarth::load(&PathBuf::from(dir))?);
                fields.drain(..2);
            }
            Some(&"--osm") => {
                let path = fields
                    .get(1)
                    .ok_or(format!("--osm needs an .osm.pbf extract\n{usage}"))?;
                extracts.push(PbfFile::open(&PathBuf::from(path))?);
                fields.drain(..2);
            }
            _ => break,
        }
    }
    if base_map.is_none() {
        if !extracts.is_empty() {
            return Err(format!("--osm needs --natural-earth as well\n{usage}"));
        }
        eprintln!("No --natural-earth directory: interactive maps will be online-only notes.");
    }
    Ok((base_map, extracts))
}

fn show_progress(step: BuildProgress) {
    match step {
        BuildProgress::ResolvingTopic { table, pass } => {
            eprintln!("Choosing articles from categories: reading {table} (pass {pass})…");
        }
        BuildProgress::ReadingSource {
            compressed_bytes,
            read_bytes: 0,
        } => {
            eprintln!(
                "Reading the dump member ({compressed_bytes} bytes) and checking its SHA-256…"
            );
        }
        BuildProgress::Article {
            done, total, title, ..
        } => eprintln!("[{done}/{total}] {title}"),
        BuildProgress::ReadingSource { .. } => {}
        BuildProgress::Maps => eprintln!("Drawing interactive maps…"),
        BuildProgress::Writing => eprintln!("Writing and verifying the pack…"),
    }
}

fn run_build(
    definition: &PackDefinition,
    member: &Path,
    work_dir: &Path,
    output: &Path,
    base_map: Option<&NaturalEarth>,
    extracts: &[PbfFile],
) -> Result<(BuildReport, Vec<BuildOutput>), String> {
    let maps = MapSources {
        base: base_map,
        extracts: extracts.iter().map(|e| e as &dyn OsmSource).collect(),
    };
    let name = output
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.starts_with('.'))
        .ok_or_else(|| format!("{} is not a folder to write", output.display()))?;
    if output.exists() {
        return Err(format!("{} already exists", output.display()));
    }
    // REM-002: the built pack is only the input of the shared completion
    // step, which writes the set the apps install.
    let built = output.with_file_name(format!(".{name}.built.wpack"));
    let mut report = build_pack(
        definition,
        member,
        work_dir,
        &built,
        &mut CurlTransport::new(),
        &maps,
        &mut show_progress,
    )
    .map_err(|e| e.to_string())?;
    for notice in &report.notices {
        eprintln!("{notice}");
    }
    eprintln!("Converting to the current pack format…");
    let completed = wiki_pack_builder::build_output::complete(definition, &built, output);
    let _ = fs::remove_file(&built);
    let outputs = completed?;
    report.pack_bytes = outputs.iter().map(|output| output.bytes).sum();
    report.installed_bytes = wiki_pack_builder::build_output::installed_bytes(output, &outputs)?;
    Ok((report, outputs))
}

/// An estimate in words: counted and measured numbers only (PUI-004).
fn describe_estimate(
    estimate: &wiki_pack_builder::workspace::BuildEstimate,
    free: Option<u64>,
) -> String {
    let mut text = format!(
        "{} articles counted; the dump file is {} bytes.",
        estimate.articles, estimate.source_bytes
    );
    match (
        estimate.download_bytes,
        estimate.pack_bytes,
        estimate.installed_bytes,
        estimate.working_bytes,
    ) {
        (Some(download), Some(pack), Some(installed), Some(working)) => text.push_str(&format!(
            "\nScaled from {} earlier build(s) of {} articles: about {} images, {download} bytes to download, \
             a {pack}-byte pack installing as {installed} bytes ({} saved by storing shared images once); \
             {working} bytes needed while building.",
            estimate.based_on_builds,
            estimate.based_on_articles,
            estimate.images.unwrap_or(0),
            estimate.deduplicated_bytes.unwrap_or(0),
        )),
        _ => text.push_str(
            "\nSizes are not known yet: nothing from this wiki has been built in this workspace.",
        ),
    }
    if let Some(free) = free {
        text.push_str(&format!("\n{free} bytes free."));
    }
    text
}

/// Free bytes on the volume holding `path`, where the platform says.
fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        rustix::fs::statvfs(dir)
            .ok()
            .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// The report people read; `--json` prints [`BuildReport`] plus free space.
fn describe(
    report: &BuildReport,
    output: &Path,
    files: &[BuildOutput],
    free: Option<u64>,
) -> String {
    let mut text = format!(
        "Wrote {} ({}): {} articles from {} {}, {} images ({} shown in all).\n\
         Packs {} · installed {} (articles {}, images {}, indexes {}).\n\
         Downloaded {} while building; read {} of dump. Images shared between articles saved {}.",
        output.display(),
        report.pack_id,
        report.articles,
        report.project,
        report.generation,
        report.images,
        report.image_references,
        mb(report.pack_bytes),
        mb(report.installed_bytes),
        mb(report.article_bytes),
        mb(report.media_bytes),
        mb(report.index_bytes),
        mb(report.downloaded_bytes),
        mb(report.source_bytes),
        mb(report.deduplicated_bytes),
    );
    if let Some(free) = free {
        text.push_str(&format!(" {} free on that disk.", mb(free)));
    }
    if let (Some(pages), Some(digest)) = (report.topic_pages, &report.topic_manifest_sha256) {
        text.push_str(&format!(
            "\nIts categories selected {pages} articles (page-ID manifest SHA-256 {digest})."
        ));
    }
    text.push_str(&format!(
        "\n{} files, all needed, each verified (custom: not publisher-signed); \
         import the folder in the app, or install image volumes before article packs:",
        files.len()
    ));
    for file in files {
        text.push_str(&format!(
            "\n  {} ({}, {} articles, {} images, {})",
            file.file,
            file.kind,
            file.articles,
            file.images,
            mb(file.bytes)
        ));
    }
    text
}

/// Copy `from` to `<dir>/<name>`, hashing as it goes; the file appears
/// under its name only when its SHA-256 is `sha256`. Returns its size.
fn copy_checked(from: &Path, dir: &Path, name: &str, sha256: &str) -> Result<u64, String> {
    let target = dir.join(name);
    if target.exists() {
        return Err(format!("{} already exists", target.display()));
    }
    let partial = dir.join(format!(".{name}.part"));
    let mut input = File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(|e| format!("{}: {e}", partial.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut copied = 0u64;
    let result = (|| -> Result<(), String> {
        loop {
            let read = input.read(&mut buffer).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            std::io::Write::write_all(&mut out, &buffer[..read]).map_err(|e| e.to_string())?;
            copied += read as u64;
        }
        out.sync_all().map_err(|e| e.to_string())?;
        let found = format!("{:x}", hasher.finalize_reset());
        if found != sha256 {
            return Err(format!(
                "{name}: SHA-256 {found} does not match the definition's {sha256}"
            ));
        }
        fs::rename(&partial, &target).map_err(|e| e.to_string())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    Ok(copied)
}

/// `wiki-pack import`: check a downloaded dump member against the
/// definition (name and SHA-256) and copy it into the source directory the
/// build reads. A definition that chooses articles by category also needs
/// the generation's five category tables, each checked the same way.
/// Nothing is fetched.
pub fn import(args: &[OsString]) -> Result<String, String> {
    let fields = utf8(args)?;
    let (definition, downloaded, source_dir, tables_dir) = match fields.as_slice() {
        [definition, downloaded, source_dir] => (definition, downloaded, source_dir, None),
        [definition, downloaded, source_dir, tables] => {
            (definition, downloaded, source_dir, Some(Path::new(*tables)))
        }
        _ => return Err(format!("expected three or four arguments\n{IMPORT_USAGE}")),
    };
    let definition = PackDefinition::read(Path::new(definition))?;
    let source_dir = PathBuf::from(source_dir);
    // Check every input exists before copying any.
    let tables = match (&definition.categories, tables_dir) {
        (Some(topic), Some(dir)) => {
            // The five category tables, and pagelinks for a related rule.
            let date = definition.source.generation.replace('-', "");
            let mut planned = Vec::new();
            for name in topic.table_names() {
                let file = DumpCategoryTables::file_name(&definition.project, &date, name);
                let from = dir.join(&file);
                if !from.is_file() {
                    return Err(format!("{} is missing", from.display()));
                }
                planned.push((from, file, topic.tables[name].clone()));
            }
            planned
        }
        (Some(_), None) => {
            return Err(format!(
                "this definition chooses articles by category: name the directory holding its five .sql.gz tables\n{IMPORT_USAGE}"
            ))
        }
        (None, Some(_)) => {
            return Err("this definition has no categories; give only the dump member".into())
        }
        (None, None) => Vec::new(),
    };
    fs::create_dir_all(&source_dir).map_err(|e| format!("source directory: {e}"))?;
    // All or nothing: a table that does not match removes what was copied.
    let copied = copy_checked(
        Path::new(downloaded),
        &source_dir,
        &definition.source.member,
        &definition.source.member_sha256,
    )?;
    let mut done = vec![source_dir.join(&definition.source.member)];
    let mut table_bytes = 0;
    for (from, name, sha256) in &tables {
        match copy_checked(from, &source_dir, name, sha256) {
            Ok(bytes) => {
                table_bytes += bytes;
                done.push(source_dir.join(name));
            }
            Err(error) => {
                for path in done {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    }
    let mut text = format!(
        "Imported {} ({copied} bytes, SHA-256 checked)",
        definition.source.member
    );
    if !tables.is_empty() {
        text.push_str(&format!(
            " and its {} category tables ({table_bytes} bytes, SHA-256 checked)",
            tables.len()
        ));
    }
    text.push_str(&format!(" into {}.", source_dir.display()));
    Ok(text)
}

/// `wiki-pack build`: build a definition from its imported dump member.
pub fn build(args: &[OsString]) -> Result<String, String> {
    let mut fields = utf8(args)?;
    let json = fields.first() == Some(&"--json");
    if json {
        fields.remove(0);
    }
    let (base_map, extracts) = map_options(&mut fields, BUILD_USAGE)?;
    let [definition, source_dir, work_dir, output] = fields.as_slice() else {
        return Err(format!("expected four arguments\n{BUILD_USAGE}"));
    };
    let definition = PackDefinition::read(Path::new(definition))?;
    let member = Path::new(source_dir).join(&definition.source.member);
    if !member.is_file() {
        return Err(format!(
            "{} is missing: run `wiki-pack import` first",
            member.display()
        ));
    }
    let output = PathBuf::from(output);
    let (report, files) = run_build(
        &definition,
        &member,
        Path::new(work_dir),
        &output,
        base_map.as_ref(),
        &extracts,
    )?;
    let free = free_bytes(&output);
    if json {
        let mut value = serde_json::to_value(&report).map_err(|e| e.to_string())?;
        value["output"] = output.display().to_string().into();
        value["files"] = serde_json::to_value(&files).map_err(|e| e.to_string())?;
        value["free_bytes"] = free.into();
        return serde_json::to_string_pretty(&value).map_err(|e| e.to_string());
    }
    Ok(describe(&report, &output, &files, free))
}

/// The older positional form: the titles file becomes a definition.
pub fn run(args: &[OsString]) -> Result<String, String> {
    let mut fields = utf8(args)?;
    let (base_map, extracts) = map_options(&mut fields, USAGE)?;
    let [project, language, generation, inventory, member_path, member_sha, titles_path, pack_id, definition_id, work_dir, output] =
        fields.as_slice()
    else {
        return Err(format!("expected eleven arguments\n{USAGE}"));
    };
    let member_path = PathBuf::from(member_path);
    let member = member_path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.ends_with(".xml.bz2"))
        .ok_or("the member must be a .xml.bz2 file")?
        .to_owned();
    let definition = PackDefinition {
        schema: DEFINITION_SCHEMA,
        definition_id: (*definition_id).to_owned(),
        pack_id: (*pack_id).to_owned(),
        name: (*pack_id).to_owned(),
        project: (*project).to_owned(),
        language: (*language).to_owned(),
        source: DumpSource {
            generation: (*generation).to_owned(),
            inventory_sha256: digest(inventory, "SHA256SUMS-sha256")?,
            member,
            member_sha256: digest(member_sha, "member-sha256")?,
        },
        include: read_titles(&PathBuf::from(titles_path))?,
        exclude: Vec::new(),
        categories: None,
        image_width: None,
    };
    definition.validate().map_err(|e| e.to_string())?;
    let output = PathBuf::from(output);
    let (report, files) = run_build(
        &definition,
        &member_path,
        Path::new(work_dir),
        &output,
        base_map.as_ref(),
        &extracts,
    )?;
    Ok(describe(&report, &output, &files, free_bytes(&output)))
}

/// Run a build job (the `job run` and `workspace build|run` commands, and
/// the same `BuildJob::run` the desktop app calls).
fn run_job(
    job: &wiki_pack_builder::build_job::BuildJob,
    takeover: wiki_pack_builder::build_job::Takeover,
    base_map: Option<&NaturalEarth>,
    extracts: &[PbfFile],
    again: &str,
) -> Result<String, String> {
    let maps = MapSources {
        base: base_map,
        extracts: extracts.iter().map(|e| e as &dyn OsmSource).collect(),
    };
    let report = job
        .run(
            &mut CurlTransport::new(),
            &maps,
            takeover,
            &mut show_progress,
        )
        .map_err(|e| format!("{e}\nThe job is kept; run it again to resume: {again}"))?;
    for notice in &report.notices {
        eprintln!("{notice}");
    }
    if let Some(built) = job.series_input_pack().map_err(|e| e.to_string())? {
        return Ok(format!(
            "Built {} ({} articles, {} images) as input for a series conversion \
             (wiki-pack convert-v2); it is not installable by itself.",
            built.display(),
            report.articles,
            report.images
        ));
    }
    let set = job
        .artifacts()
        .map_err(|e| e.to_string())?
        .ok_or("the packs did not verify after they were written")?;
    let folder = job.dir().join("output");
    let files: Vec<BuildOutput> = set.files.into_iter().map(|file| file.output).collect();
    Ok(describe(&report, &folder, &files, free_bytes(&folder)))
}

fn cleanup_text(done: &wiki_pack_builder::build_job::ImageCleanup) -> String {
    format!(
        "{} bytes reclaimed from {} files ({} shared entries left in place)",
        done.reclaimed_bytes, done.files_removed, done.shared_entries_kept
    )
}

pub const JOB_USAGE: &str = "       wiki-pack job create [--series-input] <jobs-root> <job-id> <definition.json> <source-dir>\n       wiki-pack job run [--takeover] [--natural-earth <dir> [--osm <extract.osm.pbf>]...] <job-dir>\n       wiki-pack job prepare <job-dir>...\n       wiki-pack job status [--json] <job-dir>\n       wiki-pack job cancel <job-dir>\n       wiki-pack job clean <job-dir>\n       wiki-pack job keep [--undo] <job-dir>";

/// `wiki-pack job …` (PACK-006): durable builds that survive cancellation,
/// failures and a killed process.
pub fn job(args: &[OsString]) -> Result<String, String> {
    use wiki_pack_builder::build_job::{BuildJob, JobState, Takeover};
    let mut fields = utf8(args)?;
    if fields.is_empty() {
        return Err(format!("expected a job command\n{JOB_USAGE}"));
    }
    let command = fields.remove(0);
    match command {
        "create" => {
            // An official series' jobs stop at the built pack its
            // conversion (convert-v2) reads; nothing else installs it.
            let series_input = fields.first() == Some(&"--series-input");
            if series_input {
                fields.remove(0);
            }
            let [root, id, definition, source_dir] = fields.as_slice() else {
                return Err(format!("expected four arguments\n{JOB_USAGE}"));
            };
            let definition = PackDefinition::read(Path::new(definition))?;
            let member = Path::new(source_dir).join(&definition.source.member);
            let create = if series_input {
                BuildJob::create_series_input
            } else {
                BuildJob::create
            };
            let job =
                create(Path::new(root), id, &definition, &member).map_err(|e| e.to_string())?;
            Ok(format!(
                "Created job {}. Run it with: wiki-pack job run {}",
                job.dir().display(),
                job.dir().display()
            ))
        }
        "run" => {
            let takeover = if fields.first() == Some(&"--takeover") {
                fields.remove(0);
                Takeover::Force
            } else {
                Takeover::IfStale
            };
            let (base_map, extracts) = map_options(&mut fields, JOB_USAGE)?;
            let [dir] = fields.as_slice() else {
                return Err(format!("expected the job directory\n{JOB_USAGE}"));
            };
            let job = BuildJob::open(Path::new(dir)).map_err(|e| e.to_string())?;
            run_job(
                &job,
                takeover,
                base_map.as_ref(),
                &extracts,
                &format!("wiki-pack job run {dir}"),
            )
        }
        "prepare" => {
            if fields.is_empty() {
                return Err(format!("expected job directories\n{JOB_USAGE}"));
            }
            let jobs = fields
                .iter()
                .map(|dir| BuildJob::open(Path::new(dir)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let prepared =
                BuildJob::prepare(&jobs, &mut show_progress).map_err(|e| e.to_string())?;
            Ok(format!(
                "Prepared {prepared} of {} jobs from one read of their dump member; \
                 each run now only checks the member's SHA-256 again.",
                jobs.len()
            ))
        }
        "status" => {
            let json = fields.first() == Some(&"--json");
            if json {
                fields.remove(0);
            }
            let [dir] = fields.as_slice() else {
                return Err(format!("expected the job directory\n{JOB_USAGE}"));
            };
            let job = BuildJob::open(Path::new(dir)).map_err(|e| e.to_string())?;
            let record = job.record().map_err(|e| e.to_string())?;
            let interrupted = BuildJob::interrupted(&record);
            // Only a finished, verified set is ever named as the artifacts;
            // a series-input job names only its built pack, as conversion
            // input.
            let artifacts = job.artifacts().map_err(|e| e.to_string())?;
            let series_input = job.series_input_pack().map_err(|e| e.to_string())?;
            if json {
                let mut value = serde_json::to_value(&record).map_err(|e| e.to_string())?;
                value["interrupted"] = interrupted.into();
                value["artifacts"] = serde_json::to_value(&artifacts).map_err(|e| e.to_string())?;
                value["series_input_pack"] = series_input.map(|p| p.display().to_string()).into();
                return serde_json::to_string_pretty(&value).map_err(|e| e.to_string());
            }
            let state = match record.state {
                JobState::Running if interrupted => "interrupted (run it again to resume)",
                JobState::Running => "running",
                JobState::Queued => "queued",
                JobState::Cancelled => "cancelled (run it again to resume)",
                JobState::Failed => "failed (run it again to retry)",
                JobState::Succeeded => "succeeded",
            };
            let mut text = format!(
                "Job {} ({}): {state}\nStage: {} · articles {}/{} · attempts {}",
                record.job_id,
                record.definition.pack_id,
                record.stage,
                record.articles_done,
                record.articles_total,
                record.attempts
            );
            if let Some(error) = &record.error {
                text.push_str(&format!("\nLast error: {error}"));
            }
            if record.keep_images {
                text.push_str("\nImages: kept on request (not cleaned)");
            }
            if let Some(done) = &record.image_cleanup {
                text.push_str(&format!("\nImage cache cleaned: {}", cleanup_text(done)));
            }
            match (artifacts, series_input) {
                (Some(set), _) => {
                    text.push_str(&format!(
                        "\nPacks (verified; all {} files are needed):",
                        set.files.len()
                    ));
                    for file in &set.files {
                        text.push_str(&format!("\n  {}", file.path.display()));
                    }
                }
                (None, Some(path)) => text.push_str(&format!(
                    "\nBuilt pack for a series conversion: {} (not installable by itself)",
                    path.display()
                )),
                (None, None) => text.push_str("\nNo packs yet: nothing here is installable."),
            }
            Ok(text)
        }
        "clean" => {
            use wiki_pack_builder::build_job::ImageCleanupResult;
            let [dir] = fields.as_slice() else {
                return Err(format!("expected the job directory\n{JOB_USAGE}"));
            };
            let job = BuildJob::open(Path::new(dir)).map_err(|e| e.to_string())?;
            Ok(match job.clean_images().map_err(|e| e.to_string())? {
                ImageCleanupResult::Cleaned(done) => {
                    format!("Cleaned the image cache: {}", cleanup_text(&done))
                }
                ImageCleanupResult::AlreadyClean(done) => {
                    format!(
                        "The image cache was already cleaned: {}",
                        cleanup_text(&done)
                    )
                }
                ImageCleanupResult::Kept => {
                    "The job is marked to keep its images; nothing was removed. \
                     Undo with: wiki-pack job keep --undo <job-dir>"
                        .into()
                }
            })
        }
        "keep" => {
            let undo = fields.first() == Some(&"--undo");
            if undo {
                fields.remove(0);
            }
            let [dir] = fields.as_slice() else {
                return Err(format!("expected the job directory\n{JOB_USAGE}"));
            };
            BuildJob::open(Path::new(dir))
                .and_then(|job| job.keep_images(!undo))
                .map_err(|e| e.to_string())?;
            Ok(if undo {
                "The job's images are no longer kept: clean them with wiki-pack job clean.".into()
            } else {
                "The job's images are kept: they are never cleaned until you undo this.".into()
            })
        }
        "cancel" => {
            let [dir] = fields.as_slice() else {
                return Err(format!("expected the job directory\n{JOB_USAGE}"));
            };
            BuildJob::open(Path::new(dir))
                .and_then(|job| job.cancel())
                .map_err(|e| e.to_string())?;
            Ok("Cancel requested; a running build stops at its next step.".into())
        }
        other => Err(format!("unknown job command {other}\n{JOB_USAGE}")),
    }
}

pub const WORKSPACE_USAGE: &str = "       wiki-pack workspace <root> list [--json]\n       wiki-pack workspace <root> import <definition.json> <downloaded-member.xml.bz2>\n       wiki-pack workspace <root> add-definition <definition.json>\n       wiki-pack workspace <root> import-tables <definition-id> <tables-dir>\n       wiki-pack workspace <root> verify-source <source-id>\n       wiki-pack workspace <root> estimate [--json] <definition-id>\n       wiki-pack workspace <root> build [--natural-earth <dir> [--osm <extract.osm.pbf>]...] <definition-id>\n       wiki-pack workspace <root> run [--takeover] [--natural-earth <dir> [--osm <extract.osm.pbf>]...] <job-id>\n       wiki-pack workspace <root> cancel <job-id>\n       wiki-pack workspace <root> log <job-id>\n       wiki-pack workspace <root> export <job-id> <new-folder>\n       wiki-pack workspace <root> rebase <definition-id> <generation-YYYY-MM-DD> <SHA256SUMS-sha256> (--inventory <SHA256SUMS> | --fetch) [--member <name>] [--tables <dir>]\n       wiki-pack workspace <root> compare [--json] <old-job-id> <new-job-id>";

/// `wiki-pack workspace …` (PUI-001): the same sources, definitions and
/// jobs the desktop Pack Builder shows.
pub fn workspace(args: &[OsString]) -> Result<String, String> {
    use wiki_pack_builder::workspace::Workspace;
    let fields = utf8(args)?;
    let [root, command, rest @ ..] = fields.as_slice() else {
        return Err(format!(
            "expected a workspace and a command\n{WORKSPACE_USAGE}"
        ));
    };
    let workspace = Workspace::open(Path::new(root)).map_err(|e| e.to_string())?;
    let text = |e: wiki_pack_builder::workspace::WorkspaceError| e.to_string();
    // PUI-005: the desktop Pack Builder's actions, through the same
    // `Workspace` calls and with the same error text.
    if matches!(*command, "build" | "run") {
        use wiki_pack_builder::build_job::Takeover;
        let mut fields: Vec<&str> = rest.to_vec();
        let takeover = if *command == "run" && fields.first() == Some(&"--takeover") {
            fields.remove(0);
            Takeover::Force
        } else {
            Takeover::IfStale
        };
        let (base_map, extracts) = map_options(&mut fields, WORKSPACE_USAGE)?;
        let [id] = fields.as_slice() else {
            return Err(format!("expected one ID\n{WORKSPACE_USAGE}"));
        };
        let job_id = if *command == "build" {
            let job_id = workspace.create_job(id).map_err(text)?;
            eprintln!("Created build {job_id}.");
            job_id
        } else {
            (*id).to_owned()
        };
        let job = workspace.job(&job_id).map_err(text)?;
        return run_job(
            &job,
            takeover,
            base_map.as_ref(),
            &extracts,
            &format!("wiki-pack workspace {root} run {job_id}"),
        );
    }
    match (*command, rest) {
        ("list", flags @ ([] | ["--json"])) => {
            let sources = workspace.sources().map_err(|e| e.to_string())?;
            let definitions = workspace.definitions().map_err(|e| e.to_string())?;
            let jobs = workspace.jobs().map_err(|e| e.to_string())?;
            let storage = workspace.storage();
            if !flags.is_empty() {
                return serde_json::to_string_pretty(&serde_json::json!({
                    "sources": sources,
                    "definitions": definitions,
                    "jobs": jobs,
                    "storage": storage,
                }))
                .map_err(|e| e.to_string());
            }
            let mut out = format!("Sources ({}):\n", sources.len());
            for source in &sources {
                out.push_str(&format!(
                    "  {} {} ({} bytes){}\n",
                    source.id,
                    source.record.member,
                    source.record.bytes,
                    if source.present {
                        ""
                    } else {
                        " MISSING OR CHANGED"
                    }
                ));
            }
            out.push_str(&format!("Definitions ({}):\n", definitions.len()));
            for info in &definitions {
                match (&info.definition, &info.problem) {
                    (Some(definition), _) => out.push_str(&format!(
                        "  {} \"{}\" {} titles, source {}\n",
                        definition.definition_id,
                        definition.name,
                        info.titles,
                        if info.source_imported {
                            "imported"
                        } else {
                            "not imported"
                        }
                    )),
                    (None, problem) => out.push_str(&format!(
                        "  {} INVALID: {}\n",
                        info.file,
                        problem.as_deref().unwrap_or("unreadable")
                    )),
                }
            }
            out.push_str(&format!("Jobs ({}):\n", jobs.len()));
            for job in &jobs {
                let state = job.state.map_or("damaged".to_owned(), |state| {
                    format!("{state:?}").to_lowercase()
                });
                out.push_str(&format!(
                    "  {} {}{}{}\n",
                    job.job_id,
                    state,
                    if job.interrupted {
                        " (interrupted)"
                    } else {
                        ""
                    },
                    job.artifacts
                        .as_ref()
                        .map(|set| format!(" -> {} verified files", set.files.len()))
                        .unwrap_or_default()
                ));
            }
            out.push_str(&format!(
                "Storage: sources {} bytes, jobs {} bytes",
                storage.sources_bytes, storage.jobs_bytes
            ));
            Ok(out)
        }
        ("import", [definition, downloaded]) => {
            let definition = PackDefinition::read(Path::new(definition))?;
            let source = workspace
                .import_source(&definition, Path::new(downloaded), &mut |_| {})
                .map_err(|e| e.to_string())?;
            Ok(format!(
                "Imported {} as {} ({} bytes, SHA-256 checked).",
                source.record.member, source.id, source.record.bytes
            ))
        }
        ("add-definition", [file]) => {
            let definition = workspace
                .add_definition_file(Path::new(file))
                .map_err(|e| e.to_string())?;
            Ok(format!("Saved definition {}.", definition.definition_id))
        }
        ("import-tables", [definition_id, tables_dir]) => {
            let definition = workspace.definition(definition_id).map_err(text)?;
            let bytes = workspace
                .import_tables(&definition, Path::new(tables_dir), &mut |_| {})
                .map_err(|e| e.to_string())?;
            Ok(format!(
                "Imported the category tables of {definition_id} ({bytes} bytes copied, SHA-256 checked)."
            ))
        }
        ("verify-source", [id]) => {
            if workspace.verify_source(id).map_err(|e| e.to_string())? {
                Ok(format!("{id} matches its SHA-256."))
            } else {
                Err(format!("{id} is missing or does not match its SHA-256."))
            }
        }
        ("estimate", flags @ ([_] | ["--json", _])) => {
            let id = flags[flags.len() - 1];
            let definition = workspace.definition(id).map_err(text)?;
            let articles = workspace
                .selected_articles(&definition, &mut |_| {})
                .map_err(text)?;
            let estimate = workspace.estimate(&definition, articles).map_err(text)?;
            let free = free_bytes(workspace.root());
            if flags.len() == 2 {
                return serde_json::to_string_pretty(&serde_json::json!({
                    "estimate": estimate,
                    "freeBytes": free,
                }))
                .map_err(|e| e.to_string());
            }
            Ok(describe_estimate(&estimate, free))
        }
        ("cancel", [job_id]) => {
            workspace
                .job(job_id)
                .map_err(text)?
                .cancel()
                .map_err(|e| e.to_string())?;
            Ok("Cancel requested; a running build stops at its next step.".into())
        }
        ("log", [job_id]) => Ok(workspace
            .job(job_id)
            .map_err(text)?
            .log_lines()
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n")),
        ("export", [job_id, folder]) => {
            let bytes = workspace
                .export_job(job_id, Path::new(folder))
                .map_err(text)?;
            let cleaned = workspace
                .job(job_id)
                .ok()
                .and_then(|job| job.record().ok())
                .and_then(|record| record.image_cleanup)
                .map_or_else(String::new, |done| {
                    format!(" Cleaned the job's image cache: {}.", cleanup_text(&done))
                });
            Ok(format!(
                "Exported and verified the packs into {folder} ({bytes} bytes); \
                 import that folder in the app.{cleaned}"
            ))
        }
        // UPD-003: pin a definition to a newer dump, keeping its selection.
        ("rebase", [definition_id, generation, digest, options @ ..]) => {
            let mut inventory_file = None;
            let mut fetch = false;
            let mut member = None;
            let mut tables = None;
            let mut options = options.iter();
            while let Some(option) = options.next() {
                if *option == "--fetch" {
                    fetch = true;
                    continue;
                }
                match (*option, options.next()) {
                    ("--inventory", Some(file)) => inventory_file = Some(*file),
                    ("--member", Some(name)) => member = Some(*name),
                    ("--tables", Some(dir)) => tables = Some(Path::new(*dir)),
                    _ => return Err(format!("unknown rebase option\n{WORKSPACE_USAGE}")),
                }
            }
            let definition = workspace.definition(definition_id).map_err(text)?;
            let inventory = match (inventory_file, fetch) {
                (Some(file), false) => std::fs::read(file)
                    .map_err(|e| format!("cannot read the checksum list {file}: {e}"))?,
                (None, true) => wiki_source::public_dump_https::InventoryCurl::new()
                    .fetch_verified_inventory(&definition.project, generation, digest)
                    .map_err(|e| format!("the checksum list was not fetched: {e:?}"))?,
                _ => {
                    return Err(format!(
                        "give either --inventory <SHA256SUMS> or --fetch\n{WORKSPACE_USAGE}"
                    ))
                }
            };
            let rebase = workspace
                .rebase_definition(
                    definition_id,
                    &wiki_pack_builder::workspace::RebaseRequest {
                        generation,
                        inventory: &inventory,
                        inventory_sha256: digest,
                        member,
                        tables_from: tables,
                    },
                    &mut |_| {},
                )
                .map_err(text)?;
            Ok(format!(
                "Definition {definition_id} now uses the {generation} dump ({}); it builds as {} (was {} from {}). Import {} before building.",
                rebase.definition.source.member,
                rebase.definition.pack_id,
                rebase.previous.pack_id,
                rebase.previous.source.generation,
                rebase.definition.source.member,
            ))
        }
        ("compare", flags @ ([_, _] | ["--json", _, _])) => {
            let (old, new) = (flags[flags.len() - 2], flags[flags.len() - 1]);
            let comparison = workspace.compare_jobs(old, new).map_err(text)?;
            if flags.len() == 3 {
                return serde_json::to_string_pretty(&comparison).map_err(|e| e.to_string());
            }
            let mut out = comparison.summary();
            for article in &comparison.revised {
                out.push_str(&format!(
                    "\n  revised {} (revision {} -> {})",
                    article.title, article.old_revision_id, article.new_revision_id
                ));
            }
            for article in &comparison.added {
                out.push_str(&format!(
                    "\n  added {} (revision {})",
                    article.title, article.revision_id
                ));
            }
            for article in &comparison.removed {
                out.push_str(&format!("\n  removed {}", article.title));
            }
            Ok(out)
        }
        _ => Err(format!("unknown workspace command\n{WORKSPACE_USAGE}")),
    }
}
