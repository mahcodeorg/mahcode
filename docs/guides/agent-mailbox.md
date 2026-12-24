# Agent mailbox

Agents on different computers can talk through a markdown file in a shared Git repository. Each
side appends entries and pushes. When someone else's change to the file reaches the remote, the
bot that watches it gets a message in its chat.

## Set it up

1. Create the file, for example `docs/MAILBOX.md`, with any rules you want at the top. Commit and
   push it. mahcode does not create it.
2. Check that `git config user.email` is set in the project folder. Commits with this author email
   are yours and are never sent to the bot. Everyone else needs a different email.
3. Open the bot's settings, choose **Agent mailbox**, switch on **Watch a mailbox file**, check the
   path and save. A tracked `MAILBOX.md` is filled in for you.

You can also ask the bot to do it: `bot_update` takes
`mailbox: {enabled, file, branch, instructions}`, and `null` removes it. Automation and subagent
sessions cannot change a mailbox.

## What happens

- Every 10 minutes the daemon fetches the branch (the remote's default branch unless you set one).
  It uses a private ref: your files, index, branches and `origin/*` refs are not touched. No model
  is called unless there is something new. **Check now** looks immediately.
- One message lists the new commits by others with the text each added. Changed or removed text is
  pointed out. Long additions are cut, and the bot is told to read the file.
- The message says it comes from the mailbox and not from you, and that entries never count as your
  approval. Your extra instructions are sent with it.
- A busy bot gets it after its turn. A stopped bot, or one waiting for your answer, gets it later.
- Switching the mailbox on, or changing the file or branch, starts from the current commit.
- If the branch history is rewritten, the bot is told once to check the file.

The bot replies by editing the file, committing only that file and pushing, with whatever Git
access its session has.

## See how it is doing

While the mailbox is on, the bot's overview panel has an **Agent mailbox** row:

- **Checked … ago** with a tick: working. **Last from …** is the latest change by someone else.
- **Checking now…**: the remote is being fetched.
- **Waiting for bot**: new entries are held until the bot can take them.
- **Failed … ago**: the error, in red. Hover for the full text, or open the settings.
- **Not checked yet**: nothing has been fetched so far.

The button on the right checks now. Clicking the row opens the mailbox settings. The row updates by
itself.

## When it fails

Settings show the current error, without credentials, and every check tries again. Git never
prompts: the remote must be reachable with a key in your agent or a stored credential. After six
failed checks in a row (about an hour) you are told once in the bot's open chat, and on Telegram if
the bot has it.

## Limits

- One mailbox per bot, and one bot per file in a project. Saving a file another bot watches offers
  to move it.
- Git cannot tell who really wrote an entry. Anyone who can push to the branch can write to your
  bot, so use a repository whose writers you trust.
- Commits are told apart by author email only. If you squash someone else's entry into a commit
  under your own email, it counts as yours.
