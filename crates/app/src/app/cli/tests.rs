use super::*;
use clap::error::ErrorKind;
use cranky_control::domain::{BarSelector, BarVerb};
use std::path::Path;

fn parse(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap()
}

fn usage_error(args: &[&str]) -> clap::Error {
    Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap_err()
}

#[test]
fn test_bare_cranky_is_cranky_run() {
    assert_eq!(parse(&[]).command(), &Command::Run);
    assert_eq!(parse(&["run"]).command(), &Command::Run);
}

#[test]
fn test_reload_commands_name_their_target_or_none() {
    let control = |command| Command::Control(command);
    assert_eq!(
        parse(&["module", "reload"]).command(),
        &control(ControlCommand::ModuleReload(None))
    );
    assert_eq!(
        parse(&["module", "reload", "clock"]).command(),
        &control(ControlCommand::ModuleReload(Some("clock".to_string())))
    );
    assert_eq!(
        parse(&["style", "reload"]).command(),
        &control(ControlCommand::StyleReload(None))
    );
    assert_eq!(
        parse(&["style", "reload", "base"]).command(),
        &control(ControlCommand::StyleReload(Some("base".to_string())))
    );
}

fn bar_command(verb: BarVerb, names: &[&str], monitors: &[&str]) -> Command {
    let owned = |list: &[&str]| list.iter().map(|item| (*item).to_owned()).collect();
    Command::Control(ControlCommand::Bar(
        verb,
        BarSelector::new(owned(names), owned(monitors)),
    ))
}

#[test]
fn test_bar_commands_carry_their_verb_and_names() {
    assert_eq!(
        parse(&["bar", "hide"]).command(),
        &bar_command(BarVerb::Hide, &[], &[])
    );
    assert_eq!(
        parse(&["bar", "show", "drawer"]).command(),
        &bar_command(BarVerb::Show, &["drawer"], &[])
    );
}

#[test]
fn test_bar_commands_carry_their_repeatable_outputs() {
    let args = [
        "bar",
        "toggle",
        "main",
        "drawer",
        "--monitor",
        "DP-1",
        "--monitor",
        "HDMI-A-1",
    ];
    assert_eq!(
        parse(&args).command(),
        &bar_command(BarVerb::Toggle, &["main", "drawer"], &["DP-1", "HDMI-A-1"])
    );
    assert_eq!(
        parse(&["bar", "hide", "--monitor", "DP-1"]).command(),
        &bar_command(BarVerb::Hide, &[], &["DP-1"])
    );
}

#[test]
fn test_surface_takes_what_bar_takes_and_keeps_its_own_spelling() {
    let selector = BarSelector::new(vec!["drawer".to_owned()], vec!["DP-1".to_owned()]);
    for (verb, name) in [
        (BarVerb::Hide, "hide"),
        (BarVerb::Show, "show"),
        (BarVerb::Toggle, "toggle"),
    ] {
        assert_eq!(
            parse(&["surface", name, "drawer", "--monitor", "DP-1"]).command(),
            &Command::Control(ControlCommand::Surface(verb, selector.clone()))
        );
    }
    assert_eq!(usage_error(&["surface"]).exit_code(), 2);
}

#[test]
fn test_there_is_no_drawer_group_and_a_bar_needs_its_verb() {
    assert_eq!(usage_error(&["drawer", "hide"]).exit_code(), 2);
    assert_eq!(usage_error(&["bar"]).exit_code(), 2);
    assert_eq!(usage_error(&["bar", "fly"]).exit_code(), 2);
}

#[test]
fn test_a_reload_group_without_its_verb_is_a_usage_error() {
    for group in ["module", "style"] {
        assert_eq!(usage_error(&[group]).exit_code(), 2, "{group}");
    }
    assert_eq!(usage_error(&["module", "fly"]).exit_code(), 2);
}

#[test]
fn test_the_instance_option_is_valid_on_a_reload_command() {
    let cli = parse(&["module", "reload", "clock", "--instance", "dev"]);
    assert_eq!(cli.instance.as_ref().map(InstanceName::as_str), Some("dev"));
    let cli = parse(&["--instance", "dev", "style", "reload"]);
    assert_eq!(cli.instance.as_ref().map(InstanceName::as_str), Some("dev"));
}

#[test]
fn test_an_unknown_command_is_a_usage_error() {
    assert_eq!(usage_error(&["fly"]).kind(), ErrorKind::InvalidSubcommand);
    assert_eq!(usage_error(&["fly"]).exit_code(), 2);
}

#[test]
fn test_help_and_version_are_displayed_and_succeed() {
    for flag in ["--help", "--version"] {
        let error = usage_error(&[flag]);
        assert!(!error.use_stderr(), "{flag}");
        assert_eq!(error.exit_code(), 0, "{flag}");
    }
    let version = usage_error(&["--version"]).to_string();
    assert!(version.contains(env!("CARGO_PKG_VERSION")), "{version}");
}

#[test]
fn test_help_documents_both_global_options_and_their_variables() {
    let help = usage_error(&["--help"]).to_string();
    for needle in [
        "--config",
        "CRANKY_CONFIG",
        "--assets-dir",
        "CRANKY_ASSETS_DIR",
        "--instance",
        "CRANKY_INSTANCE",
    ] {
        assert!(help.contains(needle), "{needle} missing from {help}");
    }
}

#[test]
fn test_global_options_are_valid_before_and_after_the_command() {
    for args in [
        ["--config", "/a.toml", "--instance", "dev", "run"],
        ["run", "--config", "/a.toml", "--instance", "dev"],
    ] {
        let cli = parse(&args);
        assert_eq!(
            cli.config_file().unwrap().as_deref(),
            Some(Path::new("/a.toml"))
        );
        assert_eq!(cli.instance.as_ref().map(InstanceName::as_str), Some("dev"));
    }
}

#[test]
fn test_an_invalid_instance_is_a_usage_error() {
    for args in [
        ["--instance", "a/b"],
        ["--instance", ""],
        ["--instance", "a b"],
    ] {
        let error = usage_error(&args);
        assert_eq!(error.kind(), ErrorKind::ValueValidation, "{args:?}");
        assert_eq!(error.exit_code(), 2);
    }
    assert_eq!(
        usage_error(&["run", "--instance", "a/b"]).kind(),
        ErrorKind::ValueValidation
    );
}

#[test]
fn test_no_config_flag_leaves_the_choice_to_the_environment_and_xdg() {
    assert_eq!(parse(&[]).config_file().unwrap(), None);
}

#[test]
fn test_an_empty_config_counts_as_not_given() {
    assert_eq!(parse(&["--config", ""]).config_file().unwrap(), None);
}

#[test]
fn test_a_relative_config_is_made_absolute_against_the_working_directory() {
    let path = parse(&["--config", "dev/config.toml"])
        .config_file()
        .unwrap()
        .unwrap();

    assert!(path.is_absolute(), "{path:?}");
    assert_eq!(
        path,
        std::env::current_dir().unwrap().join("dev/config.toml")
    );
}

#[test]
fn test_apply_puts_the_options_into_the_environment() {
    let home = cranky_test_utils::TestHome::new("cli");
    let cli = parse(&["--config", "/tmp/dev.toml", "--instance", "dev"]);

    let env = cli.apply(home.fresh_env()).unwrap();

    assert_eq!(env.config_file().path(), Path::new("/tmp/dev.toml"));
    assert_eq!(env.instance().as_str(), "dev");
}

#[test]
fn test_apply_without_options_keeps_the_xdg_config_file() {
    let home = cranky_test_utils::TestHome::new("cli_none");
    let default = home.config_dir().as_path().join("config.toml");

    let env = parse(&[]).apply(home.fresh_env()).unwrap();

    assert_eq!(env.config_file().path(), default);
}

#[test]
fn test_no_assets_dir_leaves_everything_to_the_binary() {
    assert_eq!(parse(&[]).assets_dir().unwrap(), None);
    assert_eq!(parse(&["--assets-dir", ""]).assets_dir().unwrap(), None);
}

#[test]
fn test_an_assets_dir_is_valid_before_and_after_the_command() {
    let home = cranky_test_utils::TestHome::new("cli_assets_flag");
    let dir = home.path().to_str().unwrap();
    for args in [["--assets-dir", dir, "run"], ["run", "--assets-dir", dir]] {
        let assets = parse(&args).assets_dir().unwrap().unwrap();
        assert_eq!(assets.as_path(), home.path(), "{args:?}");
    }
}

#[test]
fn test_a_relative_assets_dir_is_made_absolute() {
    let relative = parse(&["--assets-dir", "../../assets"])
        .assets_dir()
        .unwrap()
        .unwrap();

    assert_eq!(
        relative.as_path(),
        std::env::current_dir().unwrap().join("../../assets")
    );
}

#[test]
fn test_an_assets_dir_that_is_missing_or_a_file_is_an_error() {
    let home = cranky_test_utils::TestHome::new("cli_assets_bad");
    let file = home.path().join("file");
    std::fs::write(&file, "").unwrap();
    for path in [home.path().join("missing"), file] {
        let cli = parse(&["--assets-dir", path.to_str().unwrap()]);

        assert!(
            matches!(cli.assets_dir(), Err(CliError::AssetsDir(_))),
            "{path:?}"
        );
        assert!(cli.apply(home.fresh_env()).is_err(), "{path:?}");
    }
}

#[test]
fn test_apply_puts_the_assets_dir_into_the_environment() {
    let home = cranky_test_utils::TestHome::new("cli_assets_apply");
    let cli = parse(&["--assets-dir", home.path().to_str().unwrap()]);

    let env = cli.apply(home.fresh_env()).unwrap();

    assert_eq!(env.assets_dir().unwrap().as_path(), home.path());
    assert!(
        parse(&[])
            .apply(home.fresh_env())
            .unwrap()
            .assets_dir()
            .is_none()
    );
}

#[test]
fn test_module_stats_parses_with_and_without_a_name_and_json() {
    let stats = |name: Option<&str>, format| Command::Stats(name.map(str::to_owned), format);
    assert_eq!(
        parse(&["module", "stats"]).command(),
        &stats(None, inspect::Format::Text)
    );
    assert_eq!(
        parse(&["module", "stats", "clock"]).command(),
        &stats(Some("clock"), inspect::Format::Text)
    );
    assert_eq!(
        parse(&["module", "stats", "--json"]).command(),
        &stats(None, inspect::Format::Json)
    );
    assert_eq!(
        parse(&["module", "stats", "clock", "--json"]).command(),
        &stats(Some("clock"), inspect::Format::Json)
    );
    assert_eq!(usage_error(&["module", "stats", "a", "b"]).exit_code(), 2);
}

#[test]
fn test_module_instances_parses_with_and_without_json_and_module_list_stays_the_catalogue() {
    assert_eq!(
        parse(&["module", "instances"]).command(),
        &Command::Instances(inspect::Format::Text)
    );
    assert_eq!(
        parse(&["module", "instances", "--json"]).command(),
        &Command::Instances(inspect::Format::Json)
    );
    assert_eq!(
        parse(&["module", "list"]).command(),
        &Command::Inspect(inspect::Inspect::ModuleList(inspect::Format::Text))
    );
    assert_eq!(
        usage_error(&["module", "instances", "clock"]).exit_code(),
        2
    );
}

#[test]
fn test_the_inspection_commands_parse_with_and_without_json() {
    use inspect::{Format::*, Inspect::*};
    for (args, expected) in [
        (&["module", "list"][..], ModuleList(Text)),
        (&["module", "list", "--json"][..], ModuleList(Json)),
        (&["style", "list"][..], StyleList(Text)),
        (&["style", "list", "--json"][..], StyleList(Json)),
        (&["lib", "list"][..], LibList(Text)),
        (&["lib", "list", "--json"][..], LibList(Json)),
        (&["config", "paths"][..], ConfigPaths(Text)),
        (&["config", "paths", "--json"][..], ConfigPaths(Json)),
    ] {
        assert_eq!(
            parse(args).command(),
            &Command::Inspect(expected),
            "{args:?}"
        );
    }
}

#[test]
fn test_global_options_are_valid_after_an_inspection_command() {
    let cli = parse(&[
        "config",
        "paths",
        "--config",
        "/a.toml",
        "--instance",
        "dev",
    ]);

    assert_eq!(
        cli.config_file().unwrap().as_deref(),
        Some(Path::new("/a.toml"))
    );
}

#[test]
fn test_a_group_alone_or_an_unknown_verb_is_a_usage_error() {
    for args in [
        &["module"][..],
        &["config"],
        &["module", "paths"],
        &["config", "list"],
    ] {
        assert_eq!(usage_error(args).exit_code(), 2, "{args:?}");
    }
    assert_eq!(usage_error(&["style", "list", "--nope"]).exit_code(), 2);
}

#[test]
fn test_json_is_not_a_global_option() {
    assert_eq!(usage_error(&["--json", "module", "list"]).exit_code(), 2);
    assert_eq!(usage_error(&["run", "--json"]).exit_code(), 2);
}

#[test]
fn test_the_origin_of_an_option_is_the_flag_unless_it_is_empty_or_missing() {
    let home = cranky_test_utils::TestHome::new("cli_origin");
    let flag = home.path().to_str().unwrap();

    let given = parse(&["--config", "/a.toml", "--assets-dir", flag]);
    let origins = given.path_origins().unwrap();
    assert_eq!(origins.config_file(), Origin::Flag);
    let (path, origin) = origins.assets_dir().unwrap();
    assert_eq!((path.as_path(), *origin), (home.path(), Origin::Flag));

    let empty = parse(&["--config", "", "--assets-dir", ""]);
    let origins = empty.path_origins().unwrap();
    assert_eq!(origins.config_file(), Origin::Default);
    assert!(origins.assets_dir().is_none());
}

#[test]
fn test_a_value_read_from_the_environment_has_the_env_origin() {
    // `PATH` is always set, so an option bound to it is read from the environment.
    let matches = ClapCommand::new("probe")
        .arg(Arg::new("from_env").env("PATH"))
        .arg(Arg::new("from_flag").long("from-flag"))
        .arg(Arg::new("unset").long("unset"))
        .get_matches_from(["probe", "--from-flag", "x"]);

    assert_eq!(origin_of(&matches, "from_env"), Origin::Env);
    assert_eq!(origin_of(&matches, "from_flag"), Origin::Flag);
    assert_eq!(origin_of(&matches, "unset"), Origin::Default);
}

#[test]
fn test_apply_lenient_drops_an_assets_dir_that_apply_rejects() {
    let home = cranky_test_utils::TestHome::new("cli_lenient");
    let missing = home.path().join("missing");
    let cli = parse(&["--assets-dir", missing.to_str().unwrap()]);

    assert!(cli.apply(home.fresh_env()).is_err());
    let env = cli.apply_lenient(home.fresh_env()).unwrap();

    assert!(env.assets_dir().is_none());
    let real = parse(&["--assets-dir", home.path().to_str().unwrap()]);
    let env = real.apply_lenient(home.fresh_env()).unwrap();
    assert_eq!(env.assets_dir().unwrap().as_path(), home.path());
}

#[test]
fn test_module_eject_parses_every_option() {
    let module = parse(&[
        "module",
        "eject",
        "clock",
        "bar",
        "--engine",
        "rhai",
        "--with-style",
        "--force",
    ]);

    assert_eq!(
        module.command(),
        &Command::Eject(Eject::Module {
            selection: eject::Selection::Names(vec!["clock".to_owned(), "bar".to_owned()]),
            engine: eject::Engine::Rhai,
            styles: eject::Styles::Include,
            overwrite: eject::Overwrite::Allow,
        })
    );
}

#[test]
fn test_module_eject_defaults_to_lua_script_only_and_no_overwrite() {
    let defaults = parse(&["module", "eject", "--all"]);

    assert_eq!(
        defaults.command(),
        &Command::Eject(Eject::Module {
            selection: eject::Selection::All,
            engine: eject::Engine::Lua,
            styles: eject::Styles::Skip,
            overwrite: eject::Overwrite::Refuse,
        })
    );
}

#[test]
fn test_style_and_config_eject_parse_their_options() {
    let style = parse(&["style", "eject", "base", "--force"]);
    let config = parse(&["config", "eject"]);

    assert_eq!(
        style.command(),
        &Command::Eject(Eject::Style {
            selection: eject::Selection::Names(vec!["base".to_owned()]),
            overwrite: eject::Overwrite::Allow,
        })
    );
    assert_eq!(
        config.command(),
        &Command::Eject(Eject::Config {
            overwrite: eject::Overwrite::Refuse
        })
    );
}

#[test]
fn test_eject_needs_names_or_all_but_not_both() {
    for args in [
        &["module", "eject"][..],
        &["style", "eject"],
        &["module", "eject", "clock", "--all"],
        &["style", "eject", "clock", "--all"],
        &["module", "eject", "clock", "--engine", "python"],
        &["style", "eject", "clock", "--engine", "lua"],
        &["style", "eject", "clock", "--with-style"],
        &["config", "eject", "--all"],
    ] {
        assert_eq!(usage_error(args).exit_code(), 2, "{args:?}");
    }
}

#[test]
fn test_config_check_takes_json() {
    assert_eq!(
        parse(&["config", "check"]).command(),
        &Command::Check(Format::Text)
    );
    assert_eq!(
        parse(&["config", "check", "--json"]).command(),
        &Command::Check(Format::Json)
    );
}

#[test]
fn test_events_listens_to_the_surface_topic_by_default_and_to_each_topic_given() {
    let events =
        |topics: &[&str]| Command::Events(topics.iter().map(|topic| (*topic).to_owned()).collect());
    assert_eq!(parse(&["events"]).command(), &events(&["surface"]));
    assert_eq!(
        parse(&["events", "--topic", "bar", "--topic", "clock"]).command(),
        &events(&["bar", "clock"])
    );
}

#[test]
fn test_events_takes_the_global_options_after_it() {
    let cli = parse(&["events", "--instance", "dev"]);
    assert!(matches!(cli.command(), Command::Events(_)));
}
