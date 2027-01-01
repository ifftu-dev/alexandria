# A free store of reviewed community plugins

Status: draft
Updated: 2027-01-01
Triage: needs-triage
Repos: alexandria, alexandria-cloud

Course authors find reviewed community plugins in one place, and a learner who enrols gets the plugins the course needs. Every plugin is free, permanently, including updates and dependencies. This replaces the earlier proposal for paid plugins, whose last version is at commit `99e6a7bd`. Background: [plugins.md](plugins.md), [plugin-downloads-spec.md](plugin-downloads-spec.md), [network-profiles.md](network-profiles.md), [enterprise-boundary.md](enterprise-boundary.md), [ADR 0011](adr/0011-workspaces-are-views.md).

## Problem Statement

- **There is nowhere to find a plugin.** An author who wants an activity the app does not ship has to be handed a file.
- **A course cannot rely on a community plugin.** On enrolment a learner's device installs built-in plugins only.
- **Nobody has looked at a community plugin before it runs.** It is signed by its author and sandboxed, and nothing else stands behind it.

## Decisions

Settled with the owner on 2026-12-31.

1. Anyone can submit, install, author with, publish with and learn from a plugin without paying. There are no listing fees, licences, purchase prompts, donations, revenue splits or payments, on any platform.
2. Alexandria Cloud may sell separate hosted services. It cannot charge for a plugin, and no plugin check asks it about billing or entitlement.
3. Every listing is reviewed before it appears, and every new version is reviewed again.
4. A plugin that has not been reviewed can still be installed from a file, with the warnings shown today. A course never installs one on a learner's device.
5. Approval gives no authority over credentials. New plugin credentials still need the exact bundled manifest and grader ([ADR 0003](adr/0003-credential-authority.md)).

## How it works

### Submitting and reviewing

1. The author signs a submission with the key that signs the manifest, and sends the bundle, description, screenshots, test record for all five platforms and the capabilities it asks for.
2. A reviewer compares that exact version with its manifest, its listing and the last approved version, against a published checklist: integrity, needed permissions, impersonation, safety and the free rule. A refusal gives a reason and a way to resubmit.
3. The store signs the listing, and separately signs an approval for the exact version's content hash.
4. A harmful version can be withdrawn. The signed withdrawal list is numbered, and a device refuses a forged list or one older than the list it has.

### Authoring and enrolling

- Authors see what a plugin does, its screenshots, capabilities, platforms, review status and whether its results can count towards a credential. They can install it, preview it in a draft, update it and remove it.
- Lessons name a plugin and a minimum version, as in [plugin-downloads-spec.md](plugin-downloads-spec.md). Before publishing, the app lists any plugin or version that is not approved.
- Approvals travel beside the course, not inside its signed document, so refreshing one leaves the course hash alone. Public courses use the catalogue. Private courses use their private channel.
- Enrolling installs built-in and approved plugins, asking consent for what each needs. Missing files come from peers or the store by hash. Signature, hash and approval are checked on the device whatever the source.
- A missing, unsupported, declined or withdrawn activity is explained before enrolment and when opened. It cannot be completed. The rest of the course, and existing progress and credentials, are unaffected.
- Offline, a device keeps using what it has verified until it learns of a withdrawal. Then the withdrawn version neither installs nor runs. An outage alone invalidates nothing.

### Where it runs

The app browses, submits, installs, sandboxes and asks consent. The shared verification crate checks signed store data on the device. The store's address and key come from the network profile. Submission, review, signing and file delivery are a service in Alexandria Cloud. **No new server is approved yet**, so the service waits for the owner's decision; the signed formats and device checks do not depend on it.

## Build order

| # | Step | Accepted when |
|---|---|---|
| 1 | Signed listings, approvals and withdrawals, and the public checklist | Fixed vectors cover tampered bundles, wrong keys, swapped versions and old withdrawal lists |
| 2 | Browsing, installing and previewing, in the Teach workspace | No screen on any platform shows a price or a payment |
| 3 | Plugins arrive with a course | Author and learner on separate devices; peer delivery with the store down; refused consent; a withdrawn dependency; the course hash unchanged |
| 4 | App store review notes | Every delivery path is described against App Store 4.7 and Google Play's rules on downloaded code |

## Out of scope

- Payments of any kind.
- Letting a community grader issue credentials.
