use super::same_origin;

#[test]
fn compares_scheme_host_and_port_as_a_whole() {
    let own = "http://127.0.0.1:4040";
    for same in ["http://127.0.0.1:4040", "http://127.0.0.1:4040/s/1?x#y", "HTTP://127.0.0.1:4040/"] {
        assert!(same_origin(same, own), "{same}");
    }
    for other in [
        "http://127.0.0.1:40401/",
        "http://127.0.0.1:404",
        "https://127.0.0.1:4040",
        "http://127.0.0.1.evil.example:4040",
        "http://127.0.0.1:4040@evil.example/",
        "http://127.0.0.1",
        "mailto:a@b.example",
        "about:blank",
    ] {
        assert!(!same_origin(other, own), "{other}");
    }
    assert!(same_origin("http://localhost:80/a", "http://localhost"));
    assert!(same_origin("http://[::1]:4040/a", "http://[::1]:4040"));
}
