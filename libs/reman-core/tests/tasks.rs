use reman_core::tasks::{Mode, RunOptions};

use crate::support::RepositoryFixture;
use crate::support::tasks::{
    create_cyclic_workspaces, create_step, create_workspace, select_commands,
};

#[test]
fn should_stop_at_the_first_failure_when_failing_fast() {
    let fixture = RepositoryFixture::new();
    let steps = [
        create_step("first", "false"),
        create_step("second", "touch second"),
    ];
    let options = RunOptions {
        dry_run: false,
        fail_fast: true,
    };

    let result = options.run(fixture.root(), &steps);

    assert!(result.is_err() && !fixture.exists("second"));
}

#[test]
fn should_run_every_step_before_failing_without_failing_fast() {
    let fixture = RepositoryFixture::new();
    let steps = [
        create_step("first", "false"),
        create_step("second", "touch second"),
    ];
    let options = RunOptions {
        dry_run: false,
        fail_fast: false,
    };

    let result = options.run(fixture.root(), &steps);

    assert!(result.is_err() && fixture.exists("second"));
}

#[test]
fn should_name_the_running_reman_to_a_command() {
    let fixture = RepositoryFixture::new();
    let steps = [create_step("reman", "printf %s \"$REMAN\" > reman")];
    let options = RunOptions {
        dry_run: false,
        fail_fast: true,
    };

    options.run(fixture.root(), &steps).expect("the step runs");

    assert_eq!(
        fixture.read_file("reman"),
        std::env::current_exe()
            .expect("the test executable")
            .to_string_lossy()
    );
}

#[test]
fn should_run_a_workspace_task_for_every_package() {
    let fixture = create_workspace();

    let commands = select_commands(&fixture.repository(), Mode::Run, &["unit"], None);

    assert_eq!(
        commands,
        ["rs: nextest --workspace", "rs/app: browser tests"]
    );
}

#[test]
fn should_select_the_affected_packages_of_a_workspace_task() {
    let fixture = create_workspace();

    let commands = select_commands(&fixture.repository(), Mode::Run, &["unit"], Some(&["core"]));

    assert_eq!(
        commands,
        ["rs: nextest -p app -p core", "rs/app: browser tests"]
    );
}

#[test]
fn should_skip_a_project_task_when_the_project_is_unaffected() {
    let fixture = create_workspace();

    let commands = select_commands(
        &fixture.repository(),
        Mode::Run,
        &["unit"],
        Some(&["other"]),
    );

    assert_eq!(commands, ["rs: nextest -p other"]);
}

#[test]
fn should_run_a_fix_after_the_tasks_it_names() {
    let fixture = create_workspace();

    let commands = select_commands(&fixture.repository(), Mode::Fix, &["lint"], None);

    assert_eq!(commands, ["rs: fmt --all", ": padding --fix"]);
}

#[test]
fn should_generate_before_the_builds_that_read_the_generated_files() {
    let fixture = create_workspace();

    let commands = select_commands(
        &fixture.repository(),
        Mode::Run,
        &reman_core::tasks::GENERATE,
        Some(&["core"]),
    );

    assert_eq!(
        commands,
        ["rs: bindings -p app -p core", "rs: build -p app -p core"]
    );
}

#[test]
fn should_order_a_workspace_after_a_dependency_cycle_it_needs() {
    let fixture = create_cyclic_workspaces();

    let commands = select_commands(&fixture.repository(), Mode::Run, &["unit"], None);

    assert_eq!(
        commands,
        [
            "b: nextest --workspace",
            "c: nextest --workspace",
            "a: nextest --workspace"
        ]
    );
}
