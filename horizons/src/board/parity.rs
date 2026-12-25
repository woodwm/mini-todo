//! Compare desktop command application, fresh reads and mutation-service writes.
//! IDs are generated independently. Preserve row order while naming IDs by role.
use super::*;
use bearing_core::{
    Workspace,
    mutation::{Actor, ActorKind, Clock, Code, ExecutionContext, MutationPolicy, MutationRequest},
    service::{AccessPolicy, GetTaskRequest, HorizonsService, QueryContext, TaskId, TaskSummary},
};
use chrono::{DateTime, FixedOffset};
use serde_json::{Value, json};

struct LeapDay;
impl Clock for LeapDay {
    fn now(&self) -> DateTime<FixedOffset> {
        "2028-02-29T23:59:00+10:00".parse().unwrap()
    }
}

fn revision(reader: &HorizonsService, id: TaskId) -> String {
    reader
        .versioned_task(GetTaskRequest {
            id,
            include_notes: false,
        })
        .unwrap()
        .revision
}

fn normalized(items: &[Item], reader: &HorizonsService, roles: [i64; 3]) -> Vec<Value> {
    let role =
        |id: TaskId| TaskId(roles.iter().position(|&actual| actual == id.0).unwrap() as i64 + 1);
    items
        .iter()
        .map(|item| {
            let mut task = TaskSummary::from(item);
            let rev = revision(reader, task.id);
            task.id = role(task.id);
            task.parent_id = task.parent_id.map(role);
            json!([
                task,
                rev,
                item.notes,
                item.completed_on,
                item.schedule.repeat.label(),
                item.schedule.anchor
            ])
        })
        .collect()
}

#[::core::prelude::v1::test]
fn desktop_and_mutation_batches_agree_across_leap_day_and_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let day = LeapDay.now().date_naive();
    let desktop = Workspace::open(&dir.path().join("desktop"), false, day).unwrap();
    let remote = Workspace::open(&dir.path().join("service"), false, day).unwrap();
    let queries = |workspace: &Workspace| {
        workspace.queries(
            QueryContext {
                reference_date: day,
                timezone: "Australia/Brisbane".into(),
            },
            AccessPolicy::default(),
        )
    };
    let left = queries(&desktop);
    let right = queries(&remote);
    let api = remote.mutations(
        ExecutionContext {
            workspace_id: "demo".into(),
            actor: Actor {
                id: "test".into(),
                kind: ActorKind::Cli,
            },
            policy: MutationPolicy::full(),
            timezone: "Australia/Brisbane".into(),
        },
        Arc::new(LeapDay),
    );
    let request = |nonce: &str, ops| MutationRequest {
        api_version: 1,
        request_id: format!("{}-{nonce}", LeapDay.now().timestamp()),
        generation: right.generation().unwrap(),
        operations: serde_json::from_value(ops).unwrap(),
    };
    let mut commands = Commands::default();
    let (mut items, mut boards) = (vec![], vec![]);
    let mut write = |change| {
        let command = PreparedCommand::new(change, &items, &boards, day);
        let saved = desktop.execute_at(command, day).unwrap();
        let id = saved.outcomes()[0]
            .created
            .or(saved.outcomes()[0].occurrence)
            .unwrap();
        commands.apply(saved, &mut items, &mut boards);
        id
    };
    let parent = write(Change::Create {
        title: "Parent".into(),
        place: Placement::new(Horizon::Inbox, day),
        parent: None,
        project: None,
        schedule: Schedule::default(),
    });
    let child = write(Change::Create {
        title: "Child".into(),
        place: Placement::new(Horizon::Today, day),
        parent: Some(parent),
        project: None,
        schedule: Schedule {
            repeat: Repeat::Daily,
            ..Default::default()
        },
    });
    let occurrence = write(Change::Complete(child, true));
    let desktop_ids = [parent, child, occurrence];
    let result = api
        .apply(request(
            "create",
            json!([
                {"op":"create_task","title":"Parent","ref":"root"},
                {"op":"create_task","title":"Child","ref":"child","parent":{"temp_ref":"root"},
                  "schedule":{"horizon":"day","date":day,"repeat":"daily"}},
                {"op":"set_completion","target":{"temp_ref":"child"},"completed":true}
            ]),
        ))
        .unwrap();
    let ops = result.change_set.operations;
    let remote_ids = [
        ops[0].task_id.unwrap().0,
        ops[1].task_id.unwrap().0,
        ops[2].occurrence.unwrap().0,
    ];
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].progress, (1, 2));
    assert_eq!(items[1].completed_on, Some(day));
    assert_eq!(items[2].period, day.succ_opt());
    let expected = normalized(&items, &left, desktop_ids);
    let compare = || {
        assert_eq!(
            normalized(&desktop.load().unwrap(), &left, desktop_ids),
            expected
        );
        assert_eq!(
            normalized(&remote.load().unwrap(), &right, remote_ids),
            expected
        );
    };
    compare();

    // An effective first operation followed by a parent cycle must roll back both
    // data and revisions. The rejected command must not create an Undo entry.
    let command = PreparedCommand::new(
        Change::Batch(vec![
            Change::Priority(occurrence, true),
            Change::Link(parent, Some(child)),
        ]),
        &items,
        &boards,
        day,
    );
    let history = commands.labels().len();
    assert!(desktop.execute_at(command, day).is_err());
    assert_eq!(commands.labels().len(), history);
    let target = |id: i64| json!({"id":TaskId(id),"expected_revision":revision(&right,TaskId(id))});
    let error = api
        .apply(request(
            "reject",
            json!([
                {"op":"set_priority","target":target(remote_ids[2]),"priority":true},
                {"op":"set_parent","target":target(remote_ids[0]),"parent":target(remote_ids[1])}
            ]),
        ))
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidParent);
    assert_eq!(error.operation_index, Some(1));
    compare();
}
