//! Serves llmlint-ui under a path of its own, and says that the onevcs, oneharness and
//! minijinja it links beside it work.

#[tokio::main]
async fn main() {
    // Its own use of onevcs, which reads repositories through the libgit2 it brings.
    let read = onevcs::history::is_shallow(std::path::Path::new(".")).is_ok();
    let slug = oneharness_core::domain::history::project_slug("/srv/acme/shop");
    // As that minijinja writes it, whatever llmlint makes of it in its own prompts.
    let word = minijinja::render!("{{ read }}", read => true);
    let history = std::env::args().nth(1).expect("the history directory");
    let api = llmlint_ui::LlmlintApi::builder().directory(history.into());
    let router = api.build().expect("the history opens").router();
    let app = axum::Router::new().nest("/quality/llmlint", router);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    println!("{} {read} {slug} {word}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}
