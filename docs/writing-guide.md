# Writing guide

Writing rules for `gddy` guides that need judgment, so a script or Vale can't check them. Go to [`command-authoring.md`](./command-authoring.md), section "Guides", for the other guide rules.

## Lead-ins

Put a sentence or short paragraph between a heading and its first sub-heading, and between a procedure heading and its first step. The lead-in should succinctly introduce the section or procedure. It should not duplicate the content it introduces or be a collection of unstructured facts that would be better placed where the topic is discussed.

`.github/scripts/check-guide-structure.sh` checks that a lead-in exists. It can't check what the lead-in says.
