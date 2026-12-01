//! Ask a downloaded model one question through the apps' on-device runtime.
//!
//! cargo run --release -p wiki-local-model --example on_device_ask -- MODEL.gguf "question"
//!
//! The file must be one listed in the catalog (its SHA-256 is checked).

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use wiki_ai::{CancellationToken, GenerateRequest, LlmProvider, Message, MessageRole, StreamEvent};
use wiki_local_model::{catalog, runtime};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(path), Some(question)) = (args.first(), args.get(1)) else {
        eprintln!("usage: on_device_ask MODEL.gguf QUESTION");
        std::process::exit(2);
    };
    let digest = {
        use sha2::Digest;
        let bytes = std::fs::read(path).expect("read model");
        format!("{:x}", sha2::Sha256::digest(&bytes))
    };
    let spec = catalog::MODELS
        .iter()
        .find(|spec| spec.sha256 == digest)
        .expect("not a catalog model");
    let started = Instant::now();
    let model = runtime::OnDeviceModel::open(
        Path::new(path),
        spec.id,
        runtime::RuntimeSettings::for_spec(spec),
    )
    .expect("load");
    eprintln!(
        "loaded {} in {:.1}s",
        spec.name,
        started.elapsed().as_secs_f64()
    );
    let request = GenerateRequest {
        model: spec.id.into(),
        messages: vec![Message {
            role: MessageRole::User,
            content: question.clone(),
        }],
        max_output_tokens: 200,
    };
    let started = Instant::now();
    let mut first = None;
    model
        .stream(&request, &CancellationToken::default(), &mut |event| {
            match event {
                StreamEvent::TextDelta(text) => {
                    first.get_or_insert(started.elapsed());
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                }
                StreamEvent::Completed { input_tokens, output_tokens } => eprintln!(
                    "\n[{input_tokens:?} in, {output_tokens:?} out, first text {:.1}s, total {:.1}s]",
                    first.unwrap_or_default().as_secs_f64(),
                    started.elapsed().as_secs_f64()
                ),
            }
            Ok(())
        })
        .expect("stream");
}
