# Text that NoSpacedDash allows

No line below may be reported by NoSpacedDash.

A hyphen inside a word: a well-known, long-running, built-in command.

A range with an en dash and no spaces: 1–10, and a plain range 10-120.

A flag with two hyphens: pass --dry-run or -h to the command.

A negative number: the offset is -5 by default.

A hyphen with a space after it only: pre- and post-processing.

Unordered list markers are not text:

- first item
- second item
  - nested item
    - deeper item

Numbered list:

1. first step
2. second step

A table with a dash as an empty value:

| Name | Value |
| --- | --- |
| alpha | - |
| beta | – |

A spaced em dash is the job of NoEmDash, so this rule leaves it alone: alpha — beta.
