---
name: link
description: "Link GitHub issues as sub-issues or blockers. Use when organizing epics or marking dependencies between issues."
user-invocable: true
argument-hint: "<child> to <parent> | <issue> blocked by <blocker>"
---

# Link GitHub Issues

Create relationships between issues: sub-issues (parent/child) and blockers (dependencies).

## Usage

```
/link #45 to #103          # Make #45 a sub-issue of epic #103
/link #45 blocked by #108  # Mark #45 as blocked by #108
```

## Getting Node IDs

Both mutations take GraphQL node IDs, not issue numbers. Run from inside the repo so `gh` fills in `{owner}/{repo}` from the current remote (don't hardcode the owner; the repo has moved before):

```bash
gh api repos/{owner}/{repo}/issues/<number> --jq '.node_id'
```

## Sub-Issues (Parent/Child)

Sub-issues organize work under an epic. The child issue appears in the epic's sub-issue list.

```bash
PARENT_ID=$(gh api repos/{owner}/{repo}/issues/<parent_number> --jq '.node_id')
CHILD_ID=$(gh api repos/{owner}/{repo}/issues/<child_number> --jq '.node_id')

gh api graphql -f query="
mutation {
  addSubIssue(input: {
    issueId: \"$PARENT_ID\"
    subIssueId: \"$CHILD_ID\"
  }) {
    issue { number }
    subIssue { number }
  }
}"
```

An issue can have only one parent. To move it to a different epic, add `replaceParent: true` to the input.

### Finding Epics

List the open epics instead of relying on a hardcoded table, which goes stale:

```bash
gh issue list --label epic --state open --limit 50
```

## Blockers (Dependencies)

Blockers mean one issue can't be completed until another is resolved. `issueId` is the **blocked** issue; `blockingIssueId` is the **blocker**.

```bash
BLOCKED_ID=$(gh api repos/{owner}/{repo}/issues/<blocked_number> --jq '.node_id')
BLOCKER_ID=$(gh api repos/{owner}/{repo}/issues/<blocker_number> --jq '.node_id')

gh api graphql -f query="
mutation {
  addBlockedBy(input: {
    issueId: \"$BLOCKED_ID\"
    blockingIssueId: \"$BLOCKER_ID\"
  }) {
    issue { number }
    blockingIssue { number }
  }
}"
```

To undo a link, use `removeBlockedBy` (same input) or `removeSubIssue` (`issueId` + `subIssueId`).

## Complete Example

**Scenario:** make issue #150 a sub-issue of epic #103, and mark it blocked by #108.

```bash
EPIC_ID=$(gh api repos/{owner}/{repo}/issues/103 --jq '.node_id')
NEW_ID=$(gh api repos/{owner}/{repo}/issues/150 --jq '.node_id')
BLOCKER_ID=$(gh api repos/{owner}/{repo}/issues/108 --jq '.node_id')

gh api graphql -f query="
mutation {
  addSubIssue(input: { issueId: \"$EPIC_ID\", subIssueId: \"$NEW_ID\" }) {
    issue { number }
    subIssue { number }
  }
}"

gh api graphql -f query="
mutation {
  addBlockedBy(input: { issueId: \"$NEW_ID\", blockingIssueId: \"$BLOCKER_ID\" }) {
    issue { number }
    blockingIssue { number }
  }
}"
```

## Errors

- **`Field '...' doesn't exist on type 'Mutation'`**: GitHub renamed a mutation. List the current ones with
  `gh api graphql -f query='{ __type(name:"Mutation"){ fields { name } } }' --jq '.data.__type.fields[].name' | grep -iE "subissue|blocked"`
  and update this skill.
- **Rate limited**: tell the user and suggest trying again in a few minutes, or linking manually in the GitHub UI.

## Workflow

1. **Parse input**: extract the issue numbers and the relationship type.
2. **Get node IDs**: `gh api repos/{owner}/{repo}/issues/<n> --jq '.node_id'` for each issue.
3. **Create the relationship**: `addSubIssue` or `addBlockedBy`.
4. **Report back**: confirm the link was created.

## Report Back

```
Linked #150 → #103 (sub-issue)
Linked #150 ← blocked by #108
```
