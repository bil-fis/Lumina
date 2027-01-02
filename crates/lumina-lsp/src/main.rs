use lumina_lsp::Backend;
use tower_lsp::{LspService, Server};

include!(concat!(env!("OUT_DIR"), "/i18n_section.rs"));

#[tokio::main]
async fn main() {
    lumina_diag::i18n::init();
    lumina_diag::i18n::register_section_bytes(Some(i18n_blob()));
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    let (service, socket) = LspService::new(Backend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
