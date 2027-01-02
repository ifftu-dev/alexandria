use alexandria_learning_contracts::model_tasks::{KeyOwner, ModelTask, Tier};
use std::collections::BTreeSet;

#[test]
fn every_task_has_one_disclosure_and_embedding_sends_nothing() {
    let mut seen = BTreeSet::new();
    for &task in ModelTask::ALL {
        assert!(seen.insert(task));
        let row = task.row();
        assert_eq!(row.task, task);
        let fields: BTreeSet<_> = row.fields.iter().collect();
        assert_eq!(fields.len(), row.fields.len(), "{task:?}");
        if row.tier == Tier::Embedding {
            assert_eq!(row.key_owner, KeyOwner::Nobody);
            assert!(row.fields.is_empty());
        } else {
            assert!(!row.fields.is_empty());
        }
    }
    assert!(seen.contains(&ModelTask::SemanticSearch));
}

#[test]
fn contracts_link_only_the_reviewed_io_free_dependencies() {
    let tree = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "-p",
            "alexandria-learning-contracts",
            "--target",
            "all",
            "--edges",
            "normal",
            "--prefix",
            "none",
        ])
        .output()
        .unwrap();
    assert!(
        tree.status.success(),
        "{}",
        String::from_utf8_lossy(&tree.stderr)
    );
    // Keep the boundary across platforms and transitive dependencies, including
    // the provider and database crates linked by the consumers of this table.
    let reviewed = [
        "alexandria-learning-contracts",
        "block-buffer",
        "cfg-if",
        "cpufeatures",
        "crypto-common",
        "digest",
        "generic-array",
        "itoa",
        "libc",
        "memchr",
        "proc-macro2",
        "quote",
        "serde",
        "serde_core",
        "serde_derive",
        "serde_json",
        "sha2",
        "syn",
        "thiserror",
        "thiserror-impl",
        "typenum",
        "unicode-ident",
        "zmij",
    ];
    for line in String::from_utf8(tree.stdout).unwrap().lines() {
        let name = line.split_whitespace().next().unwrap();
        assert!(
            reviewed.contains(&name),
            "review the I/O boundary for {name}"
        );
    }
}

#[test]
fn tasks_keep_their_key_holder_and_model_family() {
    use KeyOwner::*;
    use ModelTask::*;
    use Tier::*;
    for &task in ModelTask::ALL {
        let expected = match task {
            SemanticSearch => (Embedding, Nobody),
            Chat | LessonTutor | ThreadTitle => (Cheap, Person),
            GeneratedProbe | ProbeConfirmation => (Strong, Person),
            StudioRun | PlanAssessment | WriteActivity | DraftVideoScenes => (Strong, Author),
            DraftSummary
            | DraftQuiz
            | DraftHintLadder
            | DraftFlashcards
            | DraftImageDescription => (Cheap, Author),
            ReviewLearningGoal | ReviewJobDescription | ReviewDocumentClaim | RankSearchResults
            | ReviewTutorAnswer => (Decision, Person),
            ReviewStudioContent => (Decision, Author),
            CloudReadJobDescription => (Strong, Operator),
            CloudReviewJobDescription | RelayIncidentReview => (Decision, Operator),
        };
        assert_eq!(
            (task.row().tier, task.row().key_owner),
            expected,
            "{task:?}"
        );
    }
}
