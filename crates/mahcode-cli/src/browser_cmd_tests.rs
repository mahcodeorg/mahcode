use super::is_native_host_launch;

#[test]
fn chrome_launch_is_detected_by_the_origin_argument() {
    let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(is_native_host_launch(&args(&["mahcode", "chrome-extension://bojpmkekkpnccfmlfnmjbomceikioike/"])));
    assert!(!is_native_host_launch(&args(&["mahcode", "browser", "doctor"])));
    assert!(!is_native_host_launch(&args(&["mahcode"])));
}
