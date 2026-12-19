use super::*;
use crate::app::cli::Command;
use cranky_test_utils::{TestHome, capture_logs};
use std::path::{Path, PathBuf};

const COMMENTED: &str = r#"# my bar
[root]
name = "panel"   # the script
height = 32
vertical_alignment = "top"
clock_format = "%H:%M"  # an option

[root.margin]
top = 4
left = 6

# when no monitor has focus
[root.unfocused]
height = 20

[root.unfocused.margin]
top = 0

# the rest
[rendering]
mode = "immediate"
"#;

const MIGRATED: &str = r#"# my bar
[bar.main]
edge = "top"
module = "panel"   # the script
size = 32

[bar.main.options]
clock_format = "%H:%M"  # an option

[bar.main.margin]
top = 4
left = 6

# when no monitor has focus
[[bar.main.rule]]
focused = false
size = 20

[bar.main.rule.margin]
top = 0

# the rest
[rendering]
mode = "immediate"
"#;

fn config_path(home: &TestHome, file: &str) -> PathBuf {
    home.path().join(file)
}

/// Runs `cranky <args> --config <path>` and returns what it printed.
fn migrate(path: &Path, args: &[&str]) -> Result<Outcome, MigrateError> {
    let cli = parsed(path, args);
    run(
        &cli,
        TestHome::new("migrate-env").fresh_env(),
        migration_of(&cli),
    )
}

fn parsed(path: &Path, args: &[&str]) -> Cli {
    let path = path.to_string_lossy();
    let all = ["cranky", "config", "migrate", "--config", &path];
    Cli::try_parse_from(all.iter().chain(args)).unwrap()
}

fn migration_of(cli: &Cli) -> Migrate {
    let Command::Migrate(command) = cli.command() else {
        panic!("not a migrate command");
    };
    *command
}

fn written(home: &TestHome, file: &str, text: &str) -> PathBuf {
    let path = config_path(home, file);
    std::fs::write(&path, text).unwrap();
    path
}

fn read(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn backup_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

#[test]
fn test_print_rewrites_every_row_and_keeps_comments_and_untouched_keys() {
    let home = TestHome::new("migrate-print");
    let path = written(&home, "config.toml", COMMENTED);

    let outcome = migrate(&path, &[]).unwrap();

    assert_eq!(outcome.stdout(), MIGRATED);
    assert_eq!(read(&path), COMMENTED, "printing writes nothing");
    assert!(!backup_of(&path).exists());
}

#[test]
fn test_a_removed_vertical_alignment_is_noted_on_stderr() {
    let home = TestHome::new("migrate-note");
    let path = written(&home, "config.toml", COMMENTED);

    let outcome = migrate(&path, &[]).unwrap();

    assert!(outcome.stderr().contains("`vertical_alignment` of [root]"));
}

#[test]
fn test_the_default_module_name_is_omitted_and_the_edge_written() {
    let home = TestHome::new("migrate-default-name");
    let path = written(
        &home,
        "config.toml",
        "[root]\nname = \"bar\"\nheight = 40\n",
    );

    let outcome = migrate(&path, &[]).unwrap();

    assert_eq!(outcome.stdout(), "[bar.main]\nedge = \"top\"\nsize = 40\n");
}

#[test]
fn test_an_empty_root_becomes_a_main_bar_on_the_top_edge() {
    let home = TestHome::new("migrate-empty-root");
    let path = written(&home, "config.toml", "[root]\n");

    let outcome = migrate(&path, &[]).unwrap();

    assert_eq!(outcome.stdout(), "[bar.main]\nedge = \"top\"\n");
}

#[test]
fn test_the_migrated_config_loads_without_a_warning() {
    let home = TestHome::new("migrate-no-warning");
    let path = written(&home, "config.toml", COMMENTED);
    let migrated = migrate(&path, &[]).unwrap();

    let logs = capture_logs(|| {
        let dto: cranky_config::adapters::dto::ConfigDto =
            toml::from_str(migrated.stdout()).unwrap();
        dto.into_domain(&verify_font()).unwrap();
    });

    assert!(!logs.contains("WARN"), "{logs}");
}

fn verify_font() -> impl cranky_config::ports::FontValidatorPort {
    struct Any;
    impl cranky_config::ports::FontValidatorPort for Any {
        fn is_valid_family(&self, _family: &str) -> bool {
            true
        }
    }
    Any
}

#[test]
fn test_a_config_without_root_is_left_alone_and_says_so() {
    let home = TestHome::new("migrate-nothing");
    let text = "# only bars\n[bar.top]\nedge = \"top\"\n";
    let path = written(&home, "config.toml", text);

    let printed = migrate(&path, &[]).unwrap();
    let kept = migrate(&path, &["--write"]).unwrap();

    assert_eq!(printed.stdout(), text);
    assert!(printed.stderr().contains("nothing to migrate"));
    assert_eq!(kept.stdout(), "");
    assert!(kept.stderr().contains("nothing to migrate"));
    assert_eq!(read(&path), text);
    assert!(!backup_of(&path).exists(), "no backup for nothing to do");
}

#[test]
fn test_a_file_that_is_not_toml_is_refused_and_not_modified() {
    let home = TestHome::new("migrate-bad-toml");
    let path = written(&home, "config.toml", "[root\nheight = ");

    let error = migrate(&path, &["--write"]).unwrap_err();

    assert!(matches!(error, MigrateError::NotToml(_)), "{error}");
    assert_eq!(read(&path), "[root\nheight = ");
    assert!(!backup_of(&path).exists());
}

#[test]
fn test_root_together_with_bars_is_refused_and_not_modified() {
    let home = TestHome::new("migrate-mixed");
    let text = "[root]\nheight = 30\n[bar.side]\nedge = \"left\"\n";
    let path = written(&home, "config.toml", text);

    let error = migrate(&path, &["--write"]).unwrap_err();

    assert!(matches!(error, MigrateError::RootWithBars), "{error}");
    assert_eq!(read(&path), text);
    assert!(!backup_of(&path).exists());
}

#[test]
fn test_a_config_that_does_not_load_is_refused() {
    let home = TestHome::new("migrate-invalid");
    let path = written(&home, "config.toml", "[root]\nheight = \"tall\"\n");

    let error = migrate(&path, &[]).unwrap_err();

    assert!(matches!(error, MigrateError::Invalid(_)), "{error}");
}

#[test]
fn test_write_saves_the_original_as_a_backup_and_replaces_the_file() {
    let home = TestHome::new("migrate-write");
    let path = written(&home, "custom.toml", COMMENTED);

    let outcome = migrate(&path, &["--write"]).unwrap();

    assert_eq!(read(&path), MIGRATED);
    assert_eq!(read(&backup_of(&path)), COMMENTED);
    assert_eq!(outcome.stdout(), "");
    let stderr = outcome.stderr();
    assert!(
        stderr.contains(&format!("backup {}", backup_of(&path).display())),
        "{stderr}"
    );
    let leftovers = std::fs::read_dir(home.path()).unwrap().count();
    assert_eq!(leftovers, 2, "only the file and its backup remain");
}

#[test]
fn test_an_existing_backup_stops_write_unless_forced() {
    let home = TestHome::new("migrate-backup-exists");
    let path = written(&home, "config.toml", COMMENTED);
    std::fs::write(backup_of(&path), "older").unwrap();

    let error = migrate(&path, &["--write"]).unwrap_err();

    assert!(matches!(error, MigrateError::BackupExists(_)), "{error}");
    assert_eq!(read(&path), COMMENTED, "the config is intact");
    assert_eq!(read(&backup_of(&path)), "older");
    assert_eq!(
        std::fs::read_dir(home.path()).unwrap().count(),
        2,
        "no temporary file is left"
    );

    migrate(&path, &["--write", "--force"]).unwrap();

    assert_eq!(read(&path), MIGRATED);
    assert_eq!(read(&backup_of(&path)), COMMENTED);
}

#[test]
fn test_force_needs_write() {
    let result = Cli::try_parse_from(["cranky", "config", "migrate", "--force"]);

    assert!(result.is_err());
}

#[cfg(unix)]
#[test]
fn test_a_symlinked_config_has_its_target_rewritten_and_the_link_kept() {
    let home = TestHome::new("migrate-symlink");
    let target = written(&home, "real.toml", COMMENTED);
    let link = config_path(&home, "config.toml");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    migrate(&link, &["--write"]).unwrap();

    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(read(&target), MIGRATED);
    assert_eq!(read(&backup_of(&target)), COMMENTED);
    assert!(!backup_of(&link).exists());
}

#[cfg(unix)]
#[test]
fn test_a_read_only_target_fails_before_any_backup_is_made() {
    use std::os::unix::fs::PermissionsExt;
    let home = TestHome::new("migrate-read-only");
    let path = written(&home, "config.toml", COMMENTED);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();

    let error = migrate(&path, &["--write"]).unwrap_err();

    assert!(matches!(error, MigrateError::Write { .. }), "{error}");
    assert_eq!(read(&path), COMMENTED);
    assert!(!backup_of(&path).exists());
}

#[test]
fn test_a_failed_backup_leaves_the_original_intact_and_no_temporary_file() {
    let home = TestHome::new("migrate-failed-write");
    let path = written(&home, "config.toml", COMMENTED);
    std::fs::create_dir(backup_of(&path)).unwrap();

    let error = migrate(&path, &["--write", "--force"]).unwrap_err();

    assert!(matches!(error, MigrateError::Write { .. }), "{error}");
    assert_eq!(read(&path), COMMENTED);
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 2);
}

#[test]
fn test_a_missing_config_is_a_read_error() {
    let home = TestHome::new("migrate-missing");

    let error = migrate(&config_path(&home, "absent.toml"), &[]).unwrap_err();

    assert!(matches!(error, MigrateError::Read { .. }), "{error}");
}

const LEGACY: &str = "[root]\nname = \"top\"\nheight = 40\nmargin = 3\nleft = [\"clock\"]\n\
                      [root.unfocused]\nheight = 20\n";

#[test]
fn test_verify_accepts_the_bar_the_root_stood_for() {
    let migrated = "[bar.main]\nmodule = \"top\"\nsize = 40\nmargin = 3\n\
                    [bar.main.options]\nleft = [\"clock\"]\n\
                    [[bar.main.rule]]\nfocused = false\nsize = 20\n";

    super::verify::same_bars(LEGACY, migrated).unwrap();
}

#[test]
fn test_verify_refuses_a_migration_that_changes_a_value() {
    for changed in [
        "[bar.main]\nmodule = \"top\"\nsize = 41\nmargin = 3\n[bar.main.options]\nleft = [\"clock\"]\n[[bar.main.rule]]\nfocused = false\nsize = 20\n",
        "[bar.main]\nmodule = \"top\"\nsize = 40\nmargin = 3\n[bar.main.options]\nleft = [\"clock\"]\n",
        "[bar.main]\nsize = 40\nmargin = 3\n[bar.main.options]\nleft = [\"clock\"]\n[[bar.main.rule]]\nfocused = false\nsize = 20\n",
    ] {
        let error = super::verify::same_bars(LEGACY, changed).unwrap_err();

        assert!(
            matches!(error, MigrateError::Mismatch(_)),
            "{error}: {changed}"
        );
    }
}
