# The child’s notebook and the guardian’s view

Status: draft
Updated: 2026-12-06

A child should be able to predict who will see their work before they start it. A guardian opening Alexandria should recognise each child, understand one recent piece of learning, and know what they can do to help. The next milestone is a paired walkthrough of the desktop and phone mocks. [Family learning research](guardian-family-learning-research.md)

## What leaves the child’s notebook

| Child’s action | What the child sees | What the adult receives |
| --- | --- | --- |
| Practise, retry, save a question, or set a personal goal | “This stays in your notebook. It won’t be sent to your guardian.” A saved question can be revisited, checked against the lesson, and retired. | These items stay out of guardian updates, recommendations, notifications, and summaries. |
| Start a shared assessment | The intended recipients and an example of the outcome and feedback they will see, before the first answer. | The agreed outcome and feedback arrive automatically. Individual practice answers stay on the learner’s device. |
| Choose to show a drawing or a private attempt | A preview of the exact item, optional words such as “Let me try first,” and each selected recipient. The child can still change their mind. | Only the selected adults receive that item. Other guardians see no trace of the share. |
| Ask for help about safety | The named recipient, what will be sent, delivery status, and an explanation that the recipient may involve someone else. | The chosen recipient gets the request. A request to an independent contact creates no guardian notification or feed entry. |

A private attempt keeps its original promise. An adult may assign a fresh assessment, and the child may choose to share the earlier attempt. Changes to assessment settings apply to future attempts. A routine lock-screen alert says “You have a learning update.” A help request addressed to that adult may signal urgency while keeping the child’s words off the lock screen.

## Starting, changing, and ending access

- **Start at the kitchen table.** A family can open an activity and plan a week on one device, including offline. An adult can create a new locally managed notebook for a young child. Claiming an existing notebook requires a separate link or recovery process. A name and birthday, an invite code alone, or possession of a device is insufficient.
- **Link an adult deliberately.** For a learner-managed profile, both profiles confirm the link and the child sees a sample update. Access settings say “linked adult.” Pairing establishes the agreed access to future learning updates. Legal guardianship and safeguarding authority require separate grounds. An item shared with a relative grants access to that item alone.
- **Respect the boundary on a shared tablet.** The adult can preview their own received items. Entering a learner-managed notebook requires the child’s profile and age-appropriate unlock. An adult-managed notebook keeps private work out of guardian updates even when an adult helps unlock the device. Reserve “Only you can open this” for a profile whose unlock actually supports it.
- **Hand over control explicitly.** Using the child’s current settings, walk through who sees an assessment, how to keep a drawing private, and how to pause a link. Support listening, pointing, and reading. The learner chooses an unlock method and reviews each link. A birthday can prompt the conversation. Independent help remains reachable during the handover.
- **Pause one recipient at a time.** A learner managing their own profile can pause an adult without that adult’s permission. Preview what the adult will see and when the pause takes effect. The adult sees that updates are paused. The learner’s reason stays private. Resuming starts with new work. Sending an earlier item requires a separate choice.
- **Handle an outage differently from a pause.** Recheck access for each recipient before sending queued updates. Hold delivery while authorisation is uncertain and discard a revoked recipient’s pending copy once revocation is known. Other authorised recipients can still receive theirs. State what was already delivered without promising its erasure. On the guardian’s screen, keep the last real activity with its update time. Silence from a device provides no evidence of missed work.

## What a guardian opens

Open on the children’s illustrated notebooks. Lead with a received request for help when there is one, otherwise show a concrete recent item such as a leaf sketch with teacher feedback. Keep the week planner easy to reach and let a homeschooling adult choose it as their start screen. Use Alexandria’s existing theme, navigation and controls on desktop and phone.

Children choose their cover and colour. Two children may choose the same colour. Pair it with names, artwork and distinct patterns on shared charts. A cover change follows the child across their notebook and earlier work. Guardians may choose higher contrast locally. A child’s identity colour stays consistent across scores and activity states.

Start a performance summary with what the shared evidence supports and one useful next step. If an assessment records success with halves and quarters and difficulty comparing thirds and sixths, suggest folding equal paper strips. Pair the child’s activity with a short adult prompt such as “Ask which piece is larger and let them show you.” Let the adult open the evidence. If the only evidence is three correct answers out of five, report that score without inferring which concept was difficult. Each adult’s recommendations may draw only on information that adult is entitled to see.

## Learning together, with a role for each child

Plan one 15-minute button graph with one set of materials. On desktop, place the children’s illustrated roles alongside one another. On a phone, stack them in the same order. One child builds the columns and another predicts what moving two buttons will change. They can swap roles. Count the session once on the family calendar. When the session ends, one child may finish while the other chooses to return tomorrow.

An adult can assign work. A child owns their personal goals. Record who proposed a goal and mark it shared when both agree. A learner can choose “Come back later,” “Ask for help,” or “I’m done for today,” with a preview of what the adult will see. Giving a reason is optional. Closing the activity quietly leaves it open. Only the learner’s request should tell the adult they want help.

## An independent route to help

An organisation responsible for a verified support contact manages that person’s availability and replacement. A linked adult can manage ordinary family contacts. They cannot remove the child’s independent route. Offer “Send a help request” only when a real recipient is configured and the delivery path has been tested. Distinguish “Waiting for connection,” “Delivered,” and “Seen.” If the family has no verified recipient, say so before asking the child to write anything, and give an accessible route to help outside Alexandria.

## Paired walkthrough before production

Use the same uncoached tasks on desktop and phone. Ask the child for their prediction before showing the adult’s screen.

1. **Plan together.** Set up one activity for two children. Have one finish and the other return tomorrow. Ask each child to identify their own role, and ask the guardian where the remaining work will appear.
2. **Predict the audience.** Use a shared assessment, a private question, and a drawing sent to just one of two linked adults. Ask the child what each adult will see. Open both recipient views and compare them with the prediction.
3. **Act on learning.** Ask the guardian what they would try next and what evidence informed that choice. Check whether they can find the relevant work and explain the proposed activity in their own words.

**Revise the mock before implementation if a child expects an item to stay private and an adult can see it.** For review, distinguish simulated behaviour from real guarantees. The current mock opens on the planner, offers one finish control for the family activity, and lets the reviewer switch into a child’s view. The pilot needs the agreed landing choice, individual outcomes, and clearly separated child and recipient views. The current guardian protocol also mirrors full rows for allowed tables. Enforcing the sharing promise will require controlling which fields leave the child’s device. [Guardian protocol and mirrored tables](../src-tauri/src/p2p/guardian.rs) · [Current guardian detail view](../src/pages/guardian/ChildDetail.vue)
