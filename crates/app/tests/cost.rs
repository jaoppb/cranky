//! The cost measurement (`scripts/cost.py`, behind `just cost`): its own tests, in Python,
//! run here so that `cargo test` and CI cover them. They measure nothing.

#[cfg(test)]
mod script {
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn its_unit_tests_pass() {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/test_cost.py");
        let output = Command::new("python3")
            .arg("-B")
            .arg(tests)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
