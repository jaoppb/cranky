//! The pre-push gate (`scripts/gate.sh`, run by lefthook through `.lefthook/pre-push/gate.sh`):
//! the hook skips `just check` only when that gate passed on exactly what is pushed.
//!
//! Each case builds a throwaway repository and runs the real scripts with the `just` and `git`
//! of `tests/gate/`. Every `GIT_*` variable is dropped: a hook in a linked worktree exports
//! `GIT_DIR`, which would point these repositories at the one being pushed.

#[cfg(test)]
mod hook {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const FULL: &str = "check\n";
    const SKIPPED: &str = "deps-check workflows-check\n";
    const HOOK: &str = ".lefthook/pre-push/gate.sh";

    fn project_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn real_git() -> PathBuf {
        let path = std::env::var_os("PATH").unwrap();
        let found = std::env::split_paths(&path)
            .map(|dir| dir.join("git"))
            .find(|candidate| candidate.is_file());
        found.unwrap()
    }

    /// A command in `dir` that sees neither the caller's repository nor the person's git config.
    fn isolated(program: &str, dir: &Path) -> Command {
        let mut command = Command::new(program);
        command.current_dir(dir);
        let inherited = std::env::vars_os().map(|(name, _)| name);
        for name in inherited.filter(|name| name.to_string_lossy().starts_with("GIT_")) {
            command.env_remove(name);
        }
        command
            .env_remove("CRANKY_GOLDEN")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = isolated("git", dir).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn install_scripts(dir: &Path) {
        for script in ["scripts/gate.sh", HOOK] {
            let target = dir.join(script);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(project_root().join(script), target).unwrap();
        }
    }

    /// A repository holding the two scripts, on branch `work`, removed on drop.
    struct Repo {
        base: PathBuf,
    }

    impl Repo {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("cranky-gate-test-{}-{sequence}", std::process::id());
            let repo = Self {
                base: std::env::temp_dir().join(name),
            };
            install_scripts(&repo.dir());
            git(&repo.dir(), &["init", "--quiet", "--initial-branch=work"]);
            git(&repo.dir(), &["config", "user.name", "gate"]);
            git(&repo.dir(), &["config", "user.email", "gate@localhost"]);
            repo.commit("first");
            repo
        }

        fn dir(&self) -> PathBuf {
            self.base.join("work")
        }

        fn record(&self) -> PathBuf {
            self.dir().join(".git/cranky-gate-passed")
        }

        fn write(&self, file: &str, content: &str) {
            std::fs::write(self.dir().join(file), content).unwrap();
        }

        fn commit(&self, message: &str) {
            git(&self.dir(), &["add", "--all"]);
            git(
                &self.dir(),
                &["commit", "--quiet", "--allow-empty", "-m", message],
            );
        }

        fn head(&self) -> String {
            git(&self.dir(), &["rev-parse", "HEAD"])
        }

        /// The line git gives the hook for `local_ref` at `HEAD`, new on the remote.
        fn line(&self, local_ref: &str) -> String {
            let zero = "0".repeat(40);
            format!("{local_ref} {} refs/heads/work {zero}\n", self.head())
        }

        /// A passed `just check` of the worktree as it is.
        fn pass(&self) {
            let outcome = Gate::new(self).run();
            assert!(outcome.output.status.success(), "{:?}", outcome.output);
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            // Best effort: a leftover directory under the temporary one harms nothing.
            drop(std::fs::remove_dir_all(&self.base));
        }
    }

    /// One run of a script, with what the fake `just` and `git` are told to do.
    struct Gate {
        dir: PathBuf,
        log: PathBuf,
        variables: Vec<(&'static str, String)>,
    }

    struct Outcome {
        output: Output,
        just_calls: String,
    }

    impl Gate {
        fn new(repo: &Repo) -> Self {
            Self {
                dir: repo.dir(),
                log: repo.base.join("just.log"),
                variables: Vec::new(),
            }
        }

        fn with(mut self, name: &'static str, value: &str) -> Self {
            self.variables.push((name, value.to_owned()));
            self
        }

        /// `gate.sh run just _check`, as `just check` does.
        fn run(self) -> Outcome {
            self.start(&["scripts/gate.sh", "run", "just", "_check"], "")
        }

        /// The pre-push hook, given git's ref lines.
        fn push(self, refs: &str) -> Outcome {
            self.start(&[HOOK, "origin", "url"], refs)
        }

        fn start(self, args: &[&str], stdin: &str) -> Outcome {
            drop(std::fs::remove_file(&self.log));
            let fakes = project_root().join("crates/app/tests/gate");
            let path = std::env::var_os("PATH").unwrap();
            let paths = std::iter::once(fakes).chain(std::env::split_paths(&path));
            let input = self.log.with_extension("stdin");
            std::fs::write(&input, stdin).unwrap();
            let output = isolated("sh", &self.dir)
                .args(args)
                .env("PATH", std::env::join_paths(paths).unwrap())
                .env("GATE_GIT", real_git())
                .env("GATE_LOG", &self.log)
                .envs(self.variables)
                .stdin(Stdio::from(std::fs::File::open(input).unwrap()))
                .output()
                .unwrap();
            let just_calls = std::fs::read_to_string(&self.log).unwrap_or_default();
            Outcome { output, just_calls }
        }
    }

    #[track_caller]
    fn assert_full(outcome: &Outcome, reason: &str) {
        let stderr = String::from_utf8_lossy(&outcome.output.stderr);
        assert_eq!(outcome.just_calls, FULL, "{stderr}");
        assert!(stderr.contains(reason), "{stderr}");
    }

    const NOT_HEAD: &str = "not the checked-out branch at HEAD";
    const NO_RECORD: &str = "no readable record";
    const DIRTY: &str = "not clean";
    const OTHER_TREE: &str = "not the one that passed";

    #[test]
    fn a_pushed_tree_that_passed_runs_only_the_network_checks_and_says_why() {
        let repo = Repo::new();
        repo.pass();
        let existing = format!(
            "refs/heads/work {} refs/heads/work {}\n",
            repo.head(),
            repo.head()
        );
        for refs in [repo.line("refs/heads/work"), repo.line("HEAD"), existing] {
            let outcome = Gate::new(&repo).push(&refs);
            assert_eq!(outcome.just_calls, SKIPPED, "{refs}");
            let stderr = String::from_utf8_lossy(&outcome.output.stderr);
            assert!(stderr.contains("already passed on tree"), "{stderr}");
        }
    }

    #[test]
    fn rewording_the_commit_keeps_the_pass() {
        let repo = Repo::new();
        repo.pass();
        git(
            &repo.dir(),
            &[
                "commit",
                "--quiet",
                "--amend",
                "--allow-empty",
                "-m",
                "reworded",
            ],
        );

        let outcome = Gate::new(&repo).push(&repo.line("refs/heads/work"));

        assert_eq!(outcome.just_calls, SKIPPED);
    }

    #[test]
    fn another_tree_with_the_same_commit_message_runs_the_full_gate() {
        let repo = Repo::new();
        repo.pass();
        repo.write("new", "content");
        repo.commit("first");

        let outcome = Gate::new(&repo).push(&repo.line("refs/heads/work"));

        assert_full(&outcome, OTHER_TREE);
    }

    #[test]
    fn an_uncommitted_untracked_or_staged_change_runs_the_full_gate() {
        let repo = Repo::new();
        repo.write("tracked", "one");
        repo.commit("tracked");
        repo.pass();
        let line = repo.line("refs/heads/work");

        repo.write("tracked", "two");
        assert_full(&Gate::new(&repo).push(&line), DIRTY);
        git(&repo.dir(), &["add", "tracked"]);
        assert_full(&Gate::new(&repo).push(&line), DIRTY);
        git(&repo.dir(), &["reset", "--quiet", "--hard"]);
        repo.write("untracked", "");
        assert_full(&Gate::new(&repo).push(&line), DIRTY);
    }

    #[test]
    fn a_missing_empty_stale_or_unreadable_record_runs_the_full_gate() {
        let repo = Repo::new();
        let line = repo.line("refs/heads/work");
        assert_full(&Gate::new(&repo).push(&line), NO_RECORD);
        std::fs::write(repo.record(), "").unwrap();
        assert_full(&Gate::new(&repo).push(&line), NO_RECORD);
        std::fs::write(repo.record(), "not a tree\n").unwrap();
        assert_full(&Gate::new(&repo).push(&line), OTHER_TREE);
        std::fs::remove_file(repo.record()).unwrap();
        std::fs::create_dir(repo.record()).unwrap();
        assert_full(&Gate::new(&repo).push(&line), NO_RECORD);
    }

    #[test]
    fn a_pass_in_another_worktree_does_not_cover_this_one() {
        let repo = Repo::new();
        let other = repo.base.join("other");
        let other_path = other.to_str().unwrap();
        git(
            &repo.dir(),
            &["worktree", "add", "--quiet", "-b", "other", other_path],
        );
        repo.pass();
        let line = format!(
            "refs/heads/other {} refs/heads/other {}\n",
            repo.head(),
            repo.head()
        );
        let mut gate = Gate::new(&repo);
        gate.dir = other;

        assert_full(&gate.push(&line), NO_RECORD);
    }

    #[test]
    fn any_other_push_runs_the_full_gate() {
        let repo = Repo::new();
        repo.pass();
        let head = repo.head();
        let zero = "0".repeat(40);
        let branch = repo.line("refs/heads/work");
        let pushes = [
            repo.line("refs/heads/another"),
            repo.line("refs/tags/v1"),
            format!("(delete) {zero} refs/heads/work {head}\n"),
            format!("refs/heads/work {zero} refs/heads/work {head}\n"),
            format!("{branch}{}", repo.line("refs/tags/v1")),
        ];
        for refs in pushes {
            let outcome = Gate::new(&repo).push(&refs);
            assert_eq!(outcome.just_calls, FULL, "{refs}");
        }
        assert_full(&Gate::new(&repo).push(""), "no ref to push");
    }

    #[test]
    fn a_detached_head_runs_the_full_gate() {
        let repo = Repo::new();
        repo.pass();
        git(&repo.dir(), &["checkout", "--quiet", "--detach"]);

        let outcome = Gate::new(&repo).push(&repo.line("HEAD"));

        assert_full(&outcome, NOT_HEAD);
    }

    #[test]
    fn a_git_that_fails_or_prints_nothing_never_skips() {
        let repo = Repo::new();
        repo.pass();
        let line = repo.line("refs/heads/work");
        for subcommand in ["rev-parse", "status", "symbolic-ref"] {
            let outcome = Gate::new(&repo)
                .with("GATE_GIT_FAILS", subcommand)
                .push(&line);
            assert_eq!(outcome.just_calls, FULL, "{subcommand} fails");
        }
        for subcommand in ["rev-parse", "symbolic-ref"] {
            let outcome = Gate::new(&repo)
                .with("GATE_GIT_EMPTY", subcommand)
                .push(&line);
            assert_eq!(outcome.just_calls, FULL, "{subcommand} is empty");
        }
    }

    #[test]
    fn a_failing_check_fails_the_push() {
        let repo = Repo::new();
        let line = repo.line("refs/heads/work");
        let full = Gate::new(&repo).with("GATE_EXIT", "3").push(&line);
        assert_eq!(full.output.status.code(), Some(3));
        repo.pass();
        let skipped = Gate::new(&repo).with("GATE_EXIT", "4").push(&line);
        assert_eq!(skipped.just_calls, SKIPPED);
        assert_eq!(skipped.output.status.code(), Some(4));
    }

    #[test]
    fn a_pass_records_the_tree_it_ran_on() {
        let repo = Repo::new();

        let outcome = Gate::new(&repo).run();

        assert_eq!(outcome.just_calls, "_check\n");
        let record = std::fs::read_to_string(repo.record()).unwrap();
        assert_eq!(
            record.trim(),
            git(&repo.dir(), &["rev-parse", "HEAD^{tree}"])
        );
    }

    #[test]
    fn a_failed_or_interrupted_run_leaves_no_record() {
        let repo = Repo::new();
        repo.pass();
        let failed = Gate::new(&repo).with("GATE_EXIT", "2").run();
        assert_eq!(failed.output.status.code(), Some(2));
        assert!(!repo.record().exists());

        repo.pass();
        let interrupted = Gate::new(&repo).with("GATE_DO", "kill -TERM $PPID").run();
        assert!(!interrupted.output.status.success());
        assert!(!repo.record().exists());
    }

    #[test]
    fn a_run_on_a_worktree_that_is_dirty_or_changes_is_not_recorded() {
        let repo = Repo::new();
        repo.write("untracked", "");
        repo.pass();
        assert!(!repo.record().exists(), "dirty before");
        std::fs::remove_file(repo.dir().join("untracked")).unwrap();

        let written = Gate::new(&repo).with("GATE_DO", ": >made-by-a-test").run();
        assert!(written.output.status.success());
        assert!(!repo.record().exists(), "dirty after");
        std::fs::remove_file(repo.dir().join("made-by-a-test")).unwrap();

        let commit = ": >new && git add new && git commit --quiet -m during";
        let committed = Gate::new(&repo).with("GATE_DO", commit).run();
        assert!(committed.output.status.success());
        assert!(!repo.record().exists(), "HEAD moved");
    }

    #[test]
    fn a_run_that_may_not_have_compared_the_golden_images_is_not_recorded() {
        let repo = Repo::new();

        let outcome = Gate::new(&repo).with("CRANKY_GOLDEN", "gallery").run();

        assert!(outcome.output.status.success());
        assert!(!repo.record().exists());
    }

    #[test]
    fn a_pass_that_cannot_be_recorded_still_passes_and_says_so() {
        let repo = Repo::new();
        for (variable, value) in [
            ("GATE_GIT_FAILS", "status"),
            ("GATE_GIT_EMPTY", "rev-parse"),
        ] {
            let outcome = Gate::new(&repo).with(variable, value).run();
            assert!(outcome.output.status.success(), "{variable}");
            assert!(!repo.record().exists(), "{variable}");
        }
        let git_dir = repo.dir().join(".git");
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        let outcome = Gate::new(&repo).run();

        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(outcome.output.status.success());
        let stderr = String::from_utf8_lossy(&outcome.output.stderr);
        assert!(stderr.contains("cannot write"), "{stderr}");
    }

    /// lefthook makes its script executable when it runs it, which would leave every worktree
    /// dirty after a push, so that no later pass were recorded.
    #[test]
    fn the_hook_script_is_committed_as_executable() {
        for script in [HOOK, "scripts/gate.sh"] {
            let metadata = std::fs::metadata(project_root().join(script)).unwrap();
            assert_eq!(metadata.permissions().mode() & 0o111, 0o111, "{script}");
        }
    }
}
