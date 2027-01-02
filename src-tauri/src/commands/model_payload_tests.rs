use alexandria_ai::Role;
use alexandria_learning_contracts::model_tasks::{KeyOwner, ModelTask};

use crate::model_payload_tests::{envelope, Fields};

#[test]
fn every_app_builder_discloses_exactly_its_task_fields() {
    use ModelTask::*;
    for &task in ModelTask::ALL {
        let mut fields = Fields::default();
        match task {
            Chat => crate::ai_chat::context::tests::disclosure(&mut fields),
            ThreadTitle => {
                let request = crate::ai_chat::title::request("chosen", "First?", "Reply.");
                envelope(task, &request, &[Role::System, Role::User], 0, false, false);
                fields.rendered(
                    &request.messages[1].content,
                    "Question:\n{question}\n\nAnswer:\n{answer}",
                    &[("question", "First?"), ("answer", "Reply.")],
                );
            }
            LessonTutor => super::studio::tests::tutor_disclosure(&mut fields),
            StudioRun => super::studio::tests::run_disclosure(&mut fields),
            GeneratedProbe | ProbeConfirmation => {
                crate::assessment::llm_probe::tests::disclosure(task, &mut fields)
            }
            ReviewLearningGoal | ReviewJobDescription | ReviewDocumentClaim
            | ReviewStudioContent | RankSearchResults | ReviewTutorAnswer => {
                super::decisions::tests::disclosure(task, &mut fields)
            }
            DraftSummary
            | DraftQuiz
            | DraftFlashcards
            | DraftHintLadder
            | DraftImageDescription => crate::studio_drafts::tests::disclosure(task, &mut fields),
            PlanAssessment | WriteActivity | DraftVideoScenes => {
                crate::studio_drafts::tests::activity_disclosure(task, &mut fields)
            }
            SemanticSearch => {} // On-device; there is no outgoing request.
            CloudReadJobDescription | CloudReviewJobDescription | RelayIncidentReview => {
                assert_eq!(task.row().key_owner, KeyOwner::Operator);
                continue;
            }
        }
        fields.assert_task(task);
    }
}
