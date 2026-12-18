use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use sha2::{Digest, Sha256};

use super::container::{read_header, read_objects, write_pack, ContainerError, Header};
use super::manifest::{
    Counts, Manifest, ManifestError, Object, PackKind, ARTICLE_SHARD, IMAGE_INDEX, RECORD_TABLE,
};
use super::records::{Record, RecordTable, RecordTableError, TitleEntry};
use super::signature::{sign, verify, EmbeddedSignature, Trust};
use crate::manifest::{License, Origin, SourceKind, SourceSnapshot};
use crate::signature::{SignatureError, TrustedKey};

/// Throwaway test keys: never pinned in `OFFICIAL_KEYS`.
const SECRET: [u8; 32] = [7; 32];
const OTHER_SECRET: [u8; 32] = [9; 32];

fn trusted(secret: &[u8; 32]) -> TrustedKey {
    TrustedKey {
        publisher: "test-publisher",
        public_key: crate::signature::public_key(secret),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn object(path: &str, bytes: &[u8]) -> Object {
    Object {
        path: path.into(),
        sha256: sha(bytes),
        bytes: bytes.len() as u64,
    }
}

fn base(kind: PackKind, origin: Origin, objects: Vec<Object>, counts: Counts) -> Manifest {
    Manifest {
        pack_id: "enwiki-biology-07".into(),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin,
        kind,
        lineage: "enwiki/biology/07".into(),
        version: 1,
        image_volumes: Vec::new(),
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "a".repeat(64),
        },
        definition_sha256: "b".repeat(64),
        license: License {
            text_spdx: "CC-BY-SA-4.0".into(),
            attribution_object: None,
        },
        counts,
        objects,
    }
}

fn custom() -> Origin {
    Origin::Custom {
        definition_id: "biology".into(),
    }
}

fn official() -> Origin {
    Origin::Official {
        publisher: "test-publisher".into(),
    }
}

/// An article pack of two frames and its contents by path.
fn article_pack(origin: Origin) -> (Manifest, BTreeMap<String, Vec<u8>>) {
    let frames = [b"first frame".to_vec(), b"the second frame".to_vec()];
    let shard: Vec<u8> = frames.concat();
    let table = RecordTable {
        records: vec![
            Record {
                page_id: 12,
                title: "Cell".into(),
                revision_id: Some(100),
                wikidata_id: Some("Q7868".into()),
                frame_offset: 0,
                frame_bytes: frames[0].len() as u64,
                frame_sha256: Sha256::digest(&frames[0]).into(),
            },
            Record {
                page_id: 40,
                title: "Mitochondrion".into(),
                revision_id: None,
                wikidata_id: None,
                frame_offset: frames[0].len() as u64,
                frame_bytes: frames[1].len() as u64,
                frame_sha256: Sha256::digest(&frames[1]).into(),
            },
        ],
        titles: vec![
            TitleEntry {
                normalized: "cell".into(),
                page_id: 12,
            },
            TitleEntry {
                normalized: "mitochondria".into(),
                page_id: 40,
            },
            TitleEntry {
                normalized: "mitochondrion".into(),
                page_id: 40,
            },
        ],
    };
    let records = table.encode(shard.len() as u64).unwrap();
    let mut contents = BTreeMap::new();
    contents.insert(ARTICLE_SHARD.to_string(), shard);
    contents.insert(RECORD_TABLE.to_string(), records);
    let objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    let mut manifest = base(
        PackKind::Articles,
        origin,
        objects,
        Counts {
            articles: 2,
            titles: 3,
            images: 0,
        },
    );
    manifest.image_volumes = vec!["enwiki/images/biology/01".into()];
    (manifest, contents)
}

fn image_volume() -> (Manifest, BTreeMap<String, Vec<u8>>) {
    let mut contents = BTreeMap::new();
    for image in [b"png bytes".as_slice(), b"jpeg bytes", b"svg bytes"] {
        contents.insert(format!("images/{}", sha(image)), image.to_vec());
    }
    contents.insert(IMAGE_INDEX.to_string(), b"{}".to_vec());
    let objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    let mut manifest = base(
        PackKind::Images,
        custom(),
        objects,
        Counts {
            articles: 0,
            titles: 0,
            images: 3,
        },
    );
    manifest.lineage = "enwiki/images/biology/01".into();
    manifest.license.attribution_object = Some(IMAGE_INDEX.into());
    (manifest, contents)
}

fn pack_bytes(
    manifest: &Manifest,
    contents: &BTreeMap<String, Vec<u8>>,
    signatures: &[EmbeddedSignature],
) -> Vec<u8> {
    let mut out = Vec::new();
    write_pack(&mut out, manifest, signatures, |object, writer| {
        writer.write_all(&contents[&object.path])
    })
    .unwrap();
    out
}

/// Read a whole pack, returning its header and each object's bytes.
fn read_all(bytes: &[u8]) -> Result<(Header, BTreeMap<String, Vec<u8>>), ContainerError> {
    let mut input = Cursor::new(bytes);
    let header = read_header(&mut input, bytes.len() as u64)?;
    let mut seen = BTreeMap::new();
    read_objects(&mut input, &header, |object, _, reader| {
        let mut buffer = Vec::new();
        reader.read_to_end(&mut buffer)?;
        seen.insert(object.path.clone(), buffer);
        Ok(())
    })?;
    Ok((header, seen))
}

#[test]
fn an_article_pack_and_an_image_volume_read_back_object_for_object() {
    for (manifest, contents) in [article_pack(custom()), image_volume()] {
        let bytes = pack_bytes(&manifest, &contents, &[]);
        let (header, seen) = read_all(&bytes).unwrap();
        assert_eq!(header.manifest, manifest);
        assert_eq!(seen, contents);
        assert_eq!(header.file_bytes(), bytes.len() as u64);
        let digest: [u8; 32] = Sha256::digest(manifest.identity_transcript().unwrap()).into();
        assert_eq!(header.digest, digest);
    }
}

#[test]
fn object_offsets_point_at_each_objects_bytes_in_the_file() {
    let (manifest, contents) = image_volume();
    let bytes = pack_bytes(&manifest, &contents, &[]);
    let (header, _) = read_all(&bytes).unwrap();
    for (object, offset) in header.object_offsets() {
        let at = offset as usize;
        assert_eq!(
            &bytes[at..at + object.bytes as usize],
            contents[&object.path]
        );
    }
}

#[test]
fn a_visitor_that_reads_only_part_of_an_object_still_gets_it_verified() {
    let (manifest, contents) = article_pack(custom());
    let bytes = pack_bytes(&manifest, &contents, &[]);
    let mut input = Cursor::new(&bytes);
    let header = read_header(&mut input, bytes.len() as u64).unwrap();
    read_objects(&mut input, &header, |_, _, reader| {
        let mut one = [0];
        reader.read_exact(&mut one)?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_damaged_byte_anywhere_in_an_object_is_refused() {
    let (manifest, contents) = image_volume();
    let bytes = pack_bytes(&manifest, &contents, &[]);
    let (header, _) = read_all(&bytes).unwrap();
    for (object, offset) in header.object_offsets() {
        for at in [offset, offset + object.bytes - 1] {
            let mut damaged = bytes.clone();
            damaged[at as usize] ^= 1;
            match read_all(&damaged) {
                Err(ContainerError::ObjectDigest(path)) => assert_eq!(path, object.path),
                other => panic!("damage at {at} gave {other:?}"),
            }
        }
    }
}

#[test]
fn trailing_or_missing_bytes_are_refused() {
    let (manifest, contents) = article_pack(custom());
    let bytes = pack_bytes(&manifest, &contents, &[]);
    let mut longer = bytes.clone();
    longer.push(0);
    let mut input = Cursor::new(&longer);
    let header = read_header(&mut input, longer.len() as u64).unwrap();
    assert!(matches!(
        read_objects(&mut input, &header, |_, _, _| Ok(())),
        Err(ContainerError::TrailingBytes)
    ));
    let shorter = &bytes[..bytes.len() - 1];
    assert!(matches!(
        read_all(shorter),
        Err(ContainerError::ResourceBudget)
    ));
    let mut input = Cursor::new(shorter);
    let header = read_header(&mut input, u64::MAX).unwrap();
    assert!(matches!(
        read_objects(&mut input, &header, |_, _, _| Ok(())),
        Err(ContainerError::ObjectLength(_))
    ));
}

#[test]
fn other_framings_are_named_not_called_damage() {
    let (manifest, contents) = article_pack(custom());
    let bytes = pack_bytes(&manifest, &contents, &[]);
    for (magic, newer) in [(b"FWPACK01", false), (b"FWPACK03", true)] {
        let mut other = bytes.clone();
        other[..8].copy_from_slice(magic);
        assert!(matches!(
            read_all(&other),
            Err(ContainerError::UnsupportedFormat { newer: n }) if n == newer
        ));
    }
    let mut junk = bytes.clone();
    junk[..8].copy_from_slice(b"PK\x03\x04abcd");
    assert!(matches!(
        read_all(&junk),
        Err(ContainerError::InvalidHeader)
    ));
}

#[test]
fn the_digest_ignores_object_order_and_changes_with_any_field() {
    let (manifest, _) = article_pack(custom());
    let mut reordered = manifest.clone();
    reordered.objects.reverse();
    assert_eq!(
        manifest.identity_transcript(),
        reordered.identity_transcript()
    );
    let mut newer = manifest.clone();
    newer.version = 2;
    assert_ne!(manifest.identity_transcript(), newer.identity_transcript());
    let mut other_lineage = manifest.clone();
    other_lineage.lineage = "enwiki/biology/08".into();
    assert_ne!(
        manifest.identity_transcript(),
        other_lineage.identity_transcript()
    );
}

#[test]
fn packs_hold_only_what_their_kind_allows() {
    let (articles, _) = article_pack(custom());
    let mut with_image = articles.clone();
    with_image.objects.push(object("images/x", b"x"));
    assert_eq!(with_image.validate(), Err(ManifestError::UnsafeObject));

    let (volume, contents) = image_volume();
    let mut misnamed = volume.clone();
    let image = misnamed
        .objects
        .iter_mut()
        .find(|o| o.path.starts_with("images/"))
        .unwrap();
    image.path = format!("images/{}", "c".repeat(64));
    assert_eq!(misnamed.validate(), Err(ManifestError::UnsafeObject));

    let mut with_shard = volume.clone();
    with_shard.objects.push(object(ARTICLE_SHARD, b"x"));
    assert_eq!(with_shard.validate(), Err(ManifestError::UnsafeObject));

    let mut miscounted = volume.clone();
    miscounted.counts.images = 2;
    assert_eq!(miscounted.validate(), Err(ManifestError::InvalidMetadata));

    let mut unattributed = volume.clone();
    unattributed.license.attribution_object = None;
    unattributed.objects.retain(|o| o.path != IMAGE_INDEX);
    assert_eq!(unattributed.validate(), Err(ManifestError::InvalidMetadata));
    let _ = contents;

    let mut unsorted = articles.clone();
    unsorted.image_volumes = vec!["enwiki/images/b".into(), "enwiki/images/a".into()];
    assert_eq!(unsorted.validate(), Err(ManifestError::InvalidMetadata));

    let mut version_zero = articles.clone();
    version_zero.version = 0;
    assert_eq!(version_zero.validate(), Err(ManifestError::UnsafeMetadata));

    for lineage in ["", "a//b", "a/../b", "a b", "/a", "Ä"] {
        let mut bad = articles.clone();
        bad.lineage = lineage.into();
        assert!(bad.validate().is_err(), "{lineage:?}");
    }
}

#[test]
fn an_official_pack_is_trusted_from_its_header_alone() {
    let (manifest, contents) = article_pack(official());
    let signature = sign(&manifest, &SECRET).unwrap();
    let bytes = pack_bytes(&manifest, &contents, &[signature.clone()]);
    let header = read_header(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(
        verify(&header, &[trusted(&SECRET)]),
        Ok(Trust::Official {
            publisher: "test-publisher",
            key_id: signature.key_id,
        })
    );
}

#[test]
fn official_packs_without_a_valid_pinned_signature_are_refused() {
    let (manifest, contents) = article_pack(official());
    let keyring = [trusted(&SECRET)];
    let header_of = |signatures: &[EmbeddedSignature], manifest: &Manifest| {
        let bytes = pack_bytes(manifest, &contents, signatures);
        read_header(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap()
    };
    assert_eq!(
        verify(&header_of(&[], &manifest), &keyring),
        Err(SignatureError::Unsigned)
    );
    let unknown = sign(&manifest, &OTHER_SECRET).unwrap();
    assert_eq!(
        verify(&header_of(&[unknown], &manifest), &keyring),
        Err(SignatureError::UnknownKey)
    );
    // A signature for another pack does not carry over.
    let mut other = manifest.clone();
    other.version = 2;
    let moved = sign(&other, &SECRET).unwrap();
    assert_eq!(
        verify(&header_of(&[moved.clone()], &manifest), &keyring),
        Err(SignatureError::BadSignature)
    );
    // One good signature among bad ones is enough.
    let good = sign(&manifest, &SECRET).unwrap();
    assert!(matches!(
        verify(&header_of(&[moved, good.clone()], &manifest), &keyring),
        Ok(Trust::Official { .. })
    ));
    let mut revoked = trusted(&SECRET);
    revoked.revoked = true;
    assert_eq!(
        verify(&header_of(&[good.clone()], &manifest), &[revoked]),
        Err(SignatureError::RevokedKey)
    );
    let mut expired = trusted(&SECRET);
    expired.valid_until = Some("20261031");
    assert_eq!(
        verify(&header_of(&[good], &manifest), &[expired]),
        Err(SignatureError::OutsideValidity)
    );
}

#[test]
fn custom_packs_carry_no_signature() {
    let (manifest, contents) = article_pack(custom());
    assert_eq!(sign(&manifest, &SECRET), Err(SignatureError::NotOfficial));
    let bytes = pack_bytes(&manifest, &contents, &[]);
    let header = read_header(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(verify(&header, &[trusted(&SECRET)]), Ok(Trust::Custom));
    let (signed, _) = article_pack(official());
    let stray = sign(&signed, &SECRET).unwrap();
    let bytes = pack_bytes(&manifest, &contents, &[stray]);
    let header = read_header(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!(
        verify(&header, &[trusted(&SECRET)]),
        Err(SignatureError::NotOfficial)
    );
}

#[test]
fn a_damaged_signature_block_is_refused() {
    let (manifest, contents) = article_pack(official());
    let signature = sign(&manifest, &SECRET).unwrap();
    let bytes = pack_bytes(&manifest, &contents, &[signature]);
    let header = read_header(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
    let last_signature_byte = header.length as usize - 1;
    let mut damaged = bytes.clone();
    damaged[last_signature_byte] ^= 1;
    let header = read_header(&mut Cursor::new(&damaged), damaged.len() as u64).unwrap();
    assert_eq!(
        verify(&header, &[trusted(&SECRET)]),
        Err(SignatureError::BadSignature)
    );
}

#[test]
fn the_record_table_round_trips_and_has_one_spelling() {
    let (_, contents) = article_pack(custom());
    let shard = contents[ARTICLE_SHARD].len() as u64;
    let table = RecordTable::decode(&contents[RECORD_TABLE], shard).unwrap();
    assert_eq!(table.records.len(), 2);
    assert_eq!(table.encode(shard).unwrap(), contents[RECORD_TABLE]);
    assert_eq!(
        RecordTable::decode(&contents[RECORD_TABLE], shard + 1),
        Err(RecordTableError::ShardSize)
    );
    let mut longer = contents[RECORD_TABLE].clone();
    longer.push(0);
    assert_eq!(
        RecordTable::decode(&longer, shard),
        Err(RecordTableError::Malformed)
    );
}

#[test]
fn record_tables_with_gaps_disorder_or_orphan_titles_are_refused() {
    let (_, contents) = article_pack(custom());
    let shard = contents[ARTICLE_SHARD].len() as u64;
    let table = RecordTable::decode(&contents[RECORD_TABLE], shard).unwrap();

    let mut swapped = table.clone();
    swapped.records.swap(0, 1);
    assert_eq!(swapped.validate(shard), Err(RecordTableError::Order));

    let mut gap = table.clone();
    gap.records[1].frame_offset += 1;
    assert_eq!(gap.validate(shard + 1), Err(RecordTableError::Order));

    let mut orphan = table.clone();
    orphan.titles.push(TitleEntry {
        normalized: "zygote".into(),
        page_id: 99,
    });
    assert_eq!(orphan.validate(shard), Err(RecordTableError::Title));

    let mut duplicate = table.clone();
    duplicate.titles.push(duplicate.titles[2].clone());
    assert_eq!(duplicate.validate(shard), Err(RecordTableError::Title));

    let mut bad_wikidata = table.clone();
    bad_wikidata.records[0].wikidata_id = Some("7868".into());
    assert_eq!(
        bad_wikidata.validate(shard),
        Err(RecordTableError::Malformed)
    );
}

/// REM-014 (owner decision 3): an article pack may carry the map of which
/// volume holds each image, only when it names volumes, and in an image
/// volume it is out of place.
#[test]
fn an_article_pack_may_carry_its_image_volume_map() {
    use super::image_volume_map::{self, IMAGE_VOLUME_MAP};
    let (articles, _) = article_pack(custom());
    let map = image_volume_map::encode(&mut [([7; 32], 0)], 1).unwrap();
    let mut with_map = articles.clone();
    with_map.objects.push(object(IMAGE_VOLUME_MAP, &map));
    assert_eq!(with_map.validate(), Ok(()));

    let mut without_volumes = with_map.clone();
    without_volumes.image_volumes.clear();
    assert_eq!(
        without_volumes.validate(),
        Err(ManifestError::InvalidMetadata)
    );

    let mut another = with_map.clone();
    another.objects.push(object("notes.txt", b"x"));
    assert_eq!(another.validate(), Err(ManifestError::UnsafeObject));

    let mut oversized = with_map.clone();
    oversized
        .objects
        .iter_mut()
        .find(|o| o.path == IMAGE_VOLUME_MAP)
        .unwrap()
        .bytes = image_volume_map::MAX_MAP_BYTES + 1;
    assert_eq!(oversized.validate(), Err(ManifestError::InvalidMetadata));

    let (volume, _) = image_volume();
    let mut in_volume = volume.clone();
    in_volume.objects.push(object(IMAGE_VOLUME_MAP, &map));
    assert_eq!(in_volume.validate(), Err(ManifestError::UnsafeObject));
}
