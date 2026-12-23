use super::*;

#[test]
fn disk_options_are_exclusive_and_respect_end_of_options() {
    let parse = |args: &[&str]| parse_args(args.iter().map(std::ffi::OsString::from));
    assert_eq!(
        parse(&["--refresh"]).unwrap(),
        (Mode::Disk(CachePolicy::Refresh), None)
    );
    assert_eq!(
        parse(&["--no-cache", "--", "--mem"]).unwrap(),
        (Mode::Disk(CachePolicy::Bypass), Some("--mem".into()))
    );
    assert_eq!(parse(&["--clear-cache"]).unwrap(), (Mode::Clear, None));
    assert_eq!(parse(&["--memory"]).unwrap(), (Mode::Memory, None));
    for args in [
        ["--refresh", "--no-cache"],
        ["--clear-cache", "."],
        ["--power", "--refresh"],
        ["--mem", "--clear-cache"],
    ] {
        assert!(parse(&args).is_err());
    }
}
