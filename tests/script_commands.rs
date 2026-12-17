use opensoulbringer::script::commands;
use opensoulbringer::script::parser::parse_script;
use opensoulbringer::script::{MockHost, ScriptVM, Value};

fn execute(source: &str) -> (ScriptVM, MockHost) {
    let script = parse_script(source).expect("test script must parse");
    let mut vm = ScriptVM::new();
    let mut host = MockHost::new();
    vm.execute_script(&script, &mut host)
        .unwrap_or_else(|err| panic!("script failed: {err}\n{source}"));
    (vm, host)
}

#[test]
fn every_corpus_action_command_reaches_a_handler() {
    let internal = ["set", "add", "addto", "remove", "removemany", "clearflags"];
    let mut generic = 0usize;
    let mut internal_seen = 0usize;
    let mut builtin_seen = 0usize;

    for name in commands::CORPUS_ACTION_COMMANDS {
        if internal.contains(name) {
            internal_seen += 1;
            continue;
        }
        if commands::is_builtin_command(name) {
            builtin_seen += 1;
            continue;
        }

        let source = format!("SETUP\n{name}\nEND\n");
        let (_vm, host) = execute(&source);
        assert_eq!(
            host.calls().len(),
            1,
            "command {name} did not reach the host exactly once"
        );
        assert_eq!(host.calls()[0].command, *name);
        assert!(host.calls()[0].args.is_empty());
        generic += 1;
    }

    assert_eq!(
        generic + internal_seen + builtin_seen,
        commands::CORPUS_ACTION_COMMANDS.len()
    );
    assert!(
        generic > 200,
        "expected many generic action commands, got {generic}"
    );
}

#[test]
fn internal_state_commands_work_through_scripts() {
    let (vm, host) = execute(
        "SETUP\nSet gt_x 10\nAdd gt_flag\nAddTo gt_x 5\nRemove gt_flag\nSet gg_y 1\nClearFlags\nEND\n",
    );
    assert!(vm.variables().is_empty());
    assert!(vm.executed_commands().contains("set"));
    assert!(vm.executed_commands().contains("add"));
    assert!(vm.executed_commands().contains("addto"));
    assert!(vm.executed_commands().contains("remove"));
    assert!(vm.executed_commands().contains("clearflags"));
    assert!(host.calls().is_empty());
}

#[test]
fn script_level_builtins_route_to_host_or_noop() {
    let source = "VIG Caller FALSE\nLoadScript setup.s\nUnloadScript setup.s\nRunS Missing\nTryToRunS Missing\nRunSetup\nLogOn\nLogOff\npause\nunpause\nabort\ncancelabort\nstepmode\nswbp\nEND\n";
    let script = parse_script(source).expect("test script must parse");
    let mut vm = ScriptVM::new();
    let mut host = MockHost::new();
    vm.register_script(&script);
    assert!(vm.run_vig("Caller", &mut host).unwrap());

    let names: Vec<&str> = host
        .calls()
        .iter()
        .map(|call| call.command.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "loadscript",
            "unloadscript",
            "runs",
            "trytoruns",
            "runsetup",
            "logon",
            "logoff",
            "pause",
            "unpause",
            "abort",
            "cancelabort",
            "stepmode",
            "swbp",
        ]
    );
    assert_eq!(
        host.calls()[0].args,
        vec![Value::Word("setup.s".to_owned())]
    );
    assert_eq!(
        host.calls()[1].args,
        vec![Value::Word("setup.s".to_owned())]
    );
    assert_eq!(
        host.calls()[2].args,
        vec![Value::Word("Missing".to_owned())]
    );
    assert_eq!(
        host.calls()[3].args,
        vec![Value::Word("Missing".to_owned())]
    );
    for call in &host.calls()[4..] {
        assert!(call.args.is_empty(), "unexpected args for {}", call.command);
    }
    assert!(vm.variables().is_empty());
}
