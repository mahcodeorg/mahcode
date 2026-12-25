use std::sync::Arc;

use mahcode_core::SessionId;
use mahcode_core::model::Message;

use crate::text_files::TextFiles;
use crate::{CompletionRequest, OpenAiConfig, OpenAiProvider};

fn images(files: TextFiles, text: String) -> usize {
    let provider = OpenAiProvider::new(OpenAiConfig::new("k").with_base_url("http://127.0.0.1:1/v1"));
    let mut request = CompletionRequest::new("m", vec![Message::user(SessionId::new(), text)]);
    request.text_files = files;
    provider.build_request_body(&request).to_string().matches("image_url\":{").count()
}

#[test]
fn only_files_really_under_the_allowed_directories_are_attached() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("bot");
    std::fs::create_dir(&folder).unwrap();
    let (mine, theirs) = (folder.join("mine.png"), dir.path().join("theirs.png"));
    std::fs::write(&mine, b"mine").unwrap();
    std::fs::write(&theirs, b"theirs").unwrap();
    let within = TextFiles::Within(Arc::from([folder.clone()]));
    let both = format!("{} and {}", mine.display(), theirs.display());

    assert_eq!(images(TextFiles::Anywhere, both.clone()), 2);
    assert_eq!(images(TextFiles::None, both.clone()), 0);
    assert_eq!(images(within.clone(), both), 1);
    let climbing = format!("{}/../theirs.png", folder.display());
    assert_eq!(images(within.clone(), climbing), 0);
    #[cfg(unix)]
    {
        let link = folder.join("link.png");
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        assert_eq!(images(within, link.display().to_string()), 0);
    }
}
