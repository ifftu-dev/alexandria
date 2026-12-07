# What families could do next in Alexandria

Status: draft
Updated: 2026-12-06

**Test a shared activity for siblings first.** A guardian could prepare one activity and give each child a meaningful part. A paper trial can establish whether that saves work before Alexandria adds a multi-child session to the planner.

## Starting point

The app already shows a linked child's enrolments, lesson progress, submissions and classroom memberships. A sealed guardian link carries an explicit list of mirrored tables. The learner also has personal goals and lesson notes. Neither belongs to the guardian activity mirror. [Guardian activity view](../src/pages/guardian/ChildDetail.vue) · [Mirror allowlist](../src-tauri/src/p2p/guardian.rs) · [Learner goals](../src/composables/useGoals.ts) · [Course notes](../src-tauri/src/course_notes.rs)

The workspace mock, `guardian-view.prototype.html`, adds illustrated, colour-coded notebooks, a week planner and observation journal, suggested activities with a paired guardian guide, and designs for offline safety requests and contact/media limits. Its activity feed builds on the existing mirror. The three proposals below extend what a family can *do* during or after a lesson.

## 1. Run one activity with children at different levels

A guardian opens one graphing game at the kitchen table. One child sorts objects and builds columns. A sibling predicts what happens if two objects move, then they check together. Let children swap roles or play with the adult alone. Start with a single authored activity, one materials list and two prompts on the same screen. The existing text lesson renderer can display these inline. The activity needs no list of children, sibling scores or copies of a child's private course material. [Text lesson renderer](../src/components/course/TextContent.vue)

In a four-week randomised home study of 148 children aged five to six and their parents, children who played graphing games improved more in statistical understanding and arithmetic than those who played a literacy game. Most families had high household income and parental education. Siblings of different ages and homeschool preparation time were outside the study. [Original experiment](https://drum.lib.umd.edu/items/cf9546f5-7d66-4cb0-880b-f40a18b9050e) · [Published study](https://doi.org/10.1016/j.cogdev.2024.101480)

A small field study of eight home-educating families in Bangalore offers a reason to test the sibling version. Children often worked on different interests or at different levels during the same hours. Some siblings also chose to study together. The sample supports offering families the choice of a shared activity. It cannot establish how common the need is. [Home-education field study, findings on siblings](https://publications.azimpremjiuniversity.edu.in/4254/1/VARIED%20TRENDS%20OF%20HOMESCHOOLING_2.pdf#page=10)

**Paper trial.** Give mixed-age homeschool families the game on paper. Compare preparation time with their usual two activities, ask each child to explain their part, and see whether families choose to play again. If one child routinely waits while the other works, revise the roles before building a shared session.

## 2. Let a learner bring back one question

After a geography lesson, the child pins “Which river did we trace?” for another day. When they reopen it, they can answer aloud to a guardian, reveal the source map, then keep or retire the question. Reuse lesson identifiers and the course-note pattern for returning to the source. Add a learner-written prompt and a chosen return date. Keep the answer ephemeral and honour the existing assessment lockout. [Lesson-linked notes and assessment guard](../src-tauri/src/course_notes.rs)

In two classroom experiments, children aged 8–12 who practised recalling geographical facts remembered more at four days in one experiment and at one and five weeks in the other. They had an opportunity to restudy the facts. The studies measured factual recall and leave the best timing and value of a family-led oral version open. [Original experiments and limitations](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0078976)

**Recall trial.** Compare a paper question with reopening the same lesson for equal time. A week later, see what children recall unaided and ask whether adults turned it into a test. Keep participation optional and results off the guardian feed.

## 3. Let the child choose a next step and the help they want

A learner working on measurement wants to build a cardboard shelf. They choose “work it out with me” today and “let me try first” next time. On the child's screen, show the adult just that choice for this conversation. Reuse the learner's existing goal identifier and leave the rest of their goals private. A guardian suggestion should take effect only when the learner accepts it. [Goal model and learner settings](../src/composables/useGoals.ts)

CAST's Universal Design for Learning guidance recommends designing tasks with learners and offering choices about tools, support and timing. This is a design framework. Whether these choices give homeschool learners more say requires testing with them. [CAST consideration 7.1](https://udlguidelines.cast.org/engagement/interests-identities/choice-autonomy/)

**Choice trial.** Try a spoken or pointed-to choice with younger learners and a self-edited choice with teens. Ask children privately whether the adult followed their preference and whether they could change their mind. Start with an in-person conversation on one device. Only consider remote delivery if families need it and can identify exactly what the other device will receive.

## What the child sees

When prototyping automatic guardian updates, give the child a way to answer “Who sees this?” from their own notebook. Show the linked adults and a concrete example of a routine learning update. For something the child chooses to share, such as a drawing they are proud of, preview the item and its recipient. Try a read-aloud version with younger children. Ask each child to predict what their guardian will see, then compare that answer with the guardian's screen. The UK Information Commissioner's Office recommends clear, age-appropriate explanations and a visible signal when guardians can monitor activity. CAST also suggests letting learners choose evidence of their own progress. [ICO guidance on guardian–child interactions](https://ico.org.uk/for-organisations/uk-gdpr-guidance-and-resources/designing-products-that-protect-privacy/childrens-code-design-guidance/design-for-meaningful-parent-or-guardian-child-interactions/) · [CAST guidance on monitoring progress](https://udlguidelines.cast.org/action-expression/strategy-development/monitoring-progress/)
