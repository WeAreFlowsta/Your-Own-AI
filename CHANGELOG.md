# Changelog

All notable changes to Your Own AI are documented here. The release workflow
extracts the entry matching the pushed tag into the GitHub release notes.

## [0.9.9] - 2026-12-31

### Highlights
- **Project settings.** Each project has one page for its instructions, the
  check your AI runs after changing files, and what it may do. Everything is
  filled in already; change only what you want. (Projects)
- **Project instructions you can read and edit.** AGENTS.md is shown one
  instruction at a time, and your AI can draft the first version. (Projects)
- **Review changes.** One button has the work on a finished reply checked
  against your instructions. (Projects)
- **Changes: what changed, and who did it.** Every file your AIs changed in
  a project, with who did it, what you asked, who allowed it and which
  instructions they were given. (Projects)
- **Work on a copy.** Your files stay as they are until you bring the
  changes in. (Projects)
- **Permission requests in plain words.** When your AI asks to do
  something, the request says what will happen and why, and warns you when
  it can't be undone, leaves your computer or reaches outside the project.
  The exact command is still there. (Projects)
- **Search in projects works on Windows.** Your AI could not search your
  files there and was told nothing matched. It can now. (Projects)
- **Projects keep to what you asked on a small context.** When a long
  session fills a 16k or 32k context, its working notes now keep your
  request in your own words. (Projects)
- **Updates on every kind of Windows drive.** An install on a drive
  Windows does not list correctly now updates itself. (Updates)

### Projects
- **Project settings**, in the menu on the project's name. The command that
  checks the work is found in the folder and runs once you turn it on; your
  own takes its place.
  "Always ask me before" has switches for publishing code, deleting files and
  installing software, and holds even when everything else is allowed. These
  choices follow you to your other devices, sealed with your own key.
- **Project instructions.** The project's AGENTS.md, one instruction at a
  time, each with Edit and Delete, or as plain text. Only what you change is
  written. Nothing is written over an edit made somewhere else, and a file
  that changed since you last saw it shows what is different. A save counts
  from your next message, also in an open session. With no instructions yet,
  "Draft it for me" writes a first version from what is in the folder, and
  nothing is saved until you say so.
- **Review changes**, on a finished reply that changed files. A model reads
  the changes without being able to change anything, goes through your
  project instructions one by one, and lists what was not followed and any
  mistakes, with "Fix these". The check runs on your computer, also when an
  online model did the work. It goes online only when you choose an online
  model for it, or say yes when nothing on your computer can do it.
- **Changes**, in the project's menu. Each file says which AI changed it last
  and when, or that it was changed since, deleted or undone. One file shows
  all its changes, newest first: what you asked, with the way back to that
  place in the conversation, the lines, who allowed it, the instructions and
  the model, the check afterward and the review. It sees what a command
  changed too. "Export this record" makes a file you can hand to somebody,
  signed with Sign It if you like. The record is kept with your
  conversations, sealed, and follows you to your other devices.
- **Work on a copy**, a switch in Project settings for projects that use git.
  New conversations work in a copy of the project, and nothing in your own
  files, branches or history changes. When the work is done you bring it in
  with one press, all of it or nothing, and Undo takes it back out. A file
  you changed meanwhile is never written over: your AI can put the two
  versions together, and you see the result first. Files only in the copy,
  because git ignores them, are named.
- **A new conversation is always listed with its project.** One started after
  a visit to another page could be missing from the project's menu.
- **What you allowed for good can be seen and taken back.** Project settings
  lists each one with "Ask again". "Don't allow" now always means this once.
- **A suggested model for project work** that fits your computer.
- **Settings has a Projects section**, in place of Agent: your recent
  projects, also those from your other devices.
- **Search in projects works on Windows.** The program that searches was
  missing from the Windows version, so every search came back with no
  matches, also when the words were there. Your AI then had to read whole
  files instead. A search that cannot run now says so on every system.
- **"Undo this turn's changes" works again.** In recent versions pressing it
  changed nothing. Files that turn made are removed and files it changed are
  put back. A file you edited since is left alone, and the reply names it,
  and any file a command changed that is not put back. Your AI is told with
  your next message, so you can ask for the change again.
- **Extras a project comes with are off until you turn them on.** Some
  projects bring their own tools, a check for the work, or programs that
  start by themselves. You are asked once, when you open the project, and
  can change the answer in Project settings.
- **What is kept in a brand-new folder stays kept.** A note or setting saved in
  the first moments of a new project could be filed under an id that was then
  replaced.
- **A project recovers when the graphics card stops answering.** The model is
  started again once by itself. If it happens again, the app says what
  happened and what usually helps.
- **Your AI goes on with the work after condensing.** On a small context, a
  model could start your request over and read the same files again.
- **Condensing takes less time and says how far it is.** A small model could
  write the same notes again and again until it ran out of room, which took
  minutes. It is stopped after the first complete one.
- **The Permissions button shows the open project's own setting** after you
  have been on another page.
- **A long session on a small context no longer loses the task.** At 16k
  and 32k, "Condensing its working notes" left no room for the
  conversation itself, so the model could go on with work nobody asked
  for. The notes are now made from your request, the work so far and the
  latest results, and your earlier requests stay in the session word for
  word. This comes with a new Projects helper, fetched with the update.
- **A long file no longer sends the work in circles.** When a reply ran
  into the end of a 16k or 32k context, the turn stopped with "truncated
  by max_tokens", or the model was told its request was malformed and
  wrote the same long file again. The session now keeps the whole lines
  that were written, makes room, and goes on after them.
- **After condensing, the work goes on from what is on disk.** The AI is
  told how far each file it wrote goes, so it does not start finished
  work again, and to read your files again before using what they say,
  rather than fill it in from memory.
- **Less condensing.** A session that had just been condensed could count
  itself as nearly full and condense again.
- **A longer file is not started again.** Writing only the first lines of
  a file that is already there, which would have deleted the rest, is
  refused, and the AI is told where to go on.
- **A permission switch made while a project opens now counts.** Choosing
  Ask, Auto or Everything before the project was ready changed the button
  but not the session, which kept the earlier choice.
- **A file that was only partly read says so.** When a long result is cut
  to fit, the AI is told it has to read that file again, not that the
  rest is missing.
- **A slow computer is given time.** A model still reading a full context
  is no longer stopped as if it were stuck, and condensing that fails is
  shown as failed.
- **A shorter notice when a model's context is tight for project work**,
  with where to change it.

### Replies
- **A long reply finishes.** A chat reply that reached its length limit
  ended in the middle of a sentence or a line of code and looked complete.
  The model now goes on where it stopped, and you get one whole reply. If it
  still can't finish, a line under the reply says so.
- **Questions and answers stay in order.** A question sent while the answer
  before it was still being saved could appear above that answer when the
  conversation was opened again. Conversations already saved that way are
  shown in the right order too.
- **One chat stays one conversation.** Right after the app starts, a second
  question followed by "New" could be saved as a conversation of its own.

### Routing
- **Questions about what has changed lately are noticed.** "Have people
  stopped using this word as much recently?" has no news word in it, so it
  stayed on your own hardware, which cannot know. Many more questions of this
  kind now go to a model that searches, and fewer ordinary ones do.
- **More ways of saying "I cannot know that" are understood**, so the
  question is asked online when your AI may do that.

### Offline models
- **A newer engine for offline models** (llama.cpp 1.3.0, build b13865).
  Two conversations that start with the same long instructions no longer
  push each other out of memory, a crash on some graphics cards is fixed,
  and a reply with HTML in it no longer ends early on a few models. The
  optional NVIDIA engine is updated with it.
- **"Fine-tune" is now "Performance".** The settings are the same: context
  size, the share on the graphics card, and speed. In AI, fine-tuning
  usually means training a model further, which this never did.

### Updates
- **Windows, an install that never updated itself:** some drives have a
  letter and open files as usual, but Windows does not list them
  correctly (often a second drive whose letter disappears after a
  restart). The app could not find its own file there, so it never
  updated. Earlier versions cannot fix this themselves: install this
  version once from the download page, over the top of the old one, and
  updates arrive by themselves from then on. The change for this in 0.9.7
  had no effect.

### Privacy
- **The diagnostic report leaves out what permission requests were for.**
  The command or file name in a request is no longer written to the log,
  and the report blanks it in lines from earlier versions.
- **The report leaves out whose computer it is.** Crash records from the
  system could carry your account's name and the computer's name. A long
  run is also no longer reported as one that ended badly.
- **The reports you send us carry no names.** The app's log could hold a
  conversation's title, the name of an AI, a project folder, a document
  or another of your devices, and the diagnostic report ends with that
  log. The log now writes "AI 2" or "project 1" instead. The report also
  blanks folders outside the app, web and network addresses, and models
  you named yourself, and leaves out log lines from earlier versions.
- **The truth matrix and grading reports** also leave out your computer's
  name, and folders with spaces in their name are blanked whole.

## [0.9.8] - 2026-12-30

### Highlights
- **Routing on one screen, and it does what it says.** Any job can go to an online model, this computer or your own server. Balanced keeps ordinary questions on your own hardware, a new question after a hard one goes back to the everyday model, and when your own hardware does not know, the question is asked online. (Routing)
- **Memory that stays on the subject.** A reply is given a past conversation only when it relates to the question. Greetings, follow-ups and plain questions are no longer answered from unrelated history. (Memory)
- **Auto response length.** The app sizes each reply to the question. Response Length is now Auto, Short and Detailed, with "More detail" under a reply. (Replies)
- **Muse Glimmer 1.5**, Meta's agent-first model, now with picture input, on a newer engine for offline models. (Offline models)
- **Project permissions that ask once.** A request to run a command is one card, the tick says exactly what it covers, and downloads from a site can be allowed for the whole project. (Projects)
- **A frontier model can lead a project while your own computer or server does the file changes, builds and tests.** (Projects)
- **A model for agent work from the first minute**, offered beside your first model where the computer can run it. (Getting started)
- **Mistral Large 4 online**, from Mistral AI in France and run in the EU. (Online models)
- **Importing from other AI tools is one step**, and you can copy an answer or export a conversation as plain text. (Conversations)
- **Updates install on Fedora again**, including Silverblue and other image-based systems, and the update notice can be closed. (Updates)

### Updates
- **Updates install on Fedora 45 again.** Fedora's package tool now
  turns away a package that carries no signature of its own, so
  "Restart to update" asked for the password and then nothing changed.
  The app now installs its update in a way Fedora accepts; the update
  was already checked against Flowsta's signed release list before
  that step. Versions 0.9.6 and 0.9.7 cannot fix themselves: on Fedora,
  install this version once from the download page
  (`sudo dnf install ./Your.Own.AI-<version>-Linux.rpm`), and updates
  install by themselves from then on.
- **A test version installs on Fedora Silverblue and other image-based systems.** Its package said its version in a form those systems could not read, so it could not be installed there at all.
- **An update that did not install offers the download page.** The
  notice still says nothing changed, and now has a Download it button
  beside Restart to update.
- **The update notice can be closed.** It sat over whatever was beneath it, with no way to move it. Closed, it is offered again the next time Your Own AI starts.
- **"Projects helper: Installing..." no longer stays on screen** while an update waits. The helper for the new version had been fetched; the row was never told.
- **The same for the NVIDIA engine** fetched ahead of an update: its row ends with "Ready for the update".
- **Updates install on Fedora Silverblue and other image-based systems** (Kinoite, Bazzite and the like). The system there is read-only, so "Restart to update" asked for the password and failed every time. The button now reads "Install update": the new version is put in place with the system's own tool, Your Own AI stays open, and it says "Restart your computer to finish". To get this version on such a system, install it once by hand: `rpm-ostree install --uninstall=your-own-ai ./Your.Own.AI-<version>-Linux.rpm`, then restart the computer.
- **On Windows, some installs on a second drive still cannot update themselves.** Install new versions from the download page, over the top of the old one. A fix is planned for the next release.
- **Nothing is left running after Your Own AI closes.** A memory search in the same moment as closing could start a helper just after the app had stopped the others, and it stayed running with no app.

### Getting started
- **The welcome step offers a second model, for agent work.** Where the graphics card runs one well and the drive has room for both, the first step shows two models: one for everyday chat and one that uses tools and works in your folders. One button downloads both; the everyday model arrives first and the second follows by itself, also after a restart. Untick "Get this one too" to take only the first. Where the first model already does agent work, the step says so and there is one download, as before.
- **The welcome steps keep the next button in view.** On each of the three steps the buttons now sit in one bar at the bottom of the window, so there is nothing to scroll for. The second step shows the three AIs whole, with the Work or Personal choice as a small switch above them. The steps say less: the notes about memory, editing later and restoring from a backup are gone from them.
- **"Agent work" is the name for it on the Offline Models page.** The suggestion that read "Projects and code" now reads "Agent work", and a model strong enough to do the hands-on steps beside an online model is marked "Can do agent work beside an online model". Projects are still called Projects.

### Projects
- **A frontier model leads a project and your own hardware does the rest.** With an online model leading, the helpers that change files, build and test now run on this computer or your own server when a model there is strong enough for it, free and private; the online model keeps the planning and the hard parts. Before, only helpers that read and search could run on your hardware. Where no model qualifies, nothing changes. "Project work runs on" in Settings decides between this computer and your server.
- **A project no model here can run offers the download of one that can.** When the model on this computer cannot hold a project, the line above the message field used to point to the Offline Models page. It now names the model that would run the project on this computer, with one Download button, says so when that model is already downloading, and says plainly when no offline model that runs projects fits this computer.
- **A waiting project says who it is waiting on, on every AI.** The line "Waiting on your server - no reply yet", and "Still thinking. A large request can take a minute or two." for an online model, only showed on an AI set to Auto. An AI set to one online model or to your server sat on "Thinking" with no word.
- **Reading helpers use your server too**, before anything online, when this computer cannot take them.
- **A turn's line says where its helpers ran**, now with "on your server".
- **A request to run a command is one card.** It was shown twice with Detailed on: in the work and above the message box. It is above the message box now, and the work shows where it is waiting.
- **Always allow downloads from a site.** When a command only downloads from one site, the card offers "Always allow downloads from (the site) in this project", and later downloads from it run without a card. Before, the tick remembered one exact command, so the next address asked again. The Permissions menu lists the sites, each with "Ask again".
- **The tick on a request says what it covers**: "Always allow this exact command in this project", or, for a script handed to Python, "Always allow Python scripts in this project", because every later script is then allowed. Where the reach cannot be told, there is no tick.
- A request no longer says "Auto stopped here" while permissions are set to Ask.

### Routing
- **Settings, Routing is one screen.** A dial for how much goes online, where your last questions went, and one list, "Where each job runs", closed until you ask for it. Nothing needs changing.
- **Any job can go to this computer or your own server.** Everyday questions, hard questions, leading a project, reading and searching, and changing files each have Recommended, an online model, This computer and Your server. With no plan the same list covers chat and project work on your own hardware.
- **Balanced does what it says.** An ordinary question now stays on your own hardware when the model there is as good. Before, only a question with a code or math word in it could stay.
- **"Your server" for leading a project moves the lead.** The server's best model leads whenever the server answers.
- **Planning follows the lead.** "Writing a plan first" uses the model that leads unless you choose one for it.
- **The web search tool uses your pick for current information**, and that pick lists only models that can search.
- **A new question after a hard one goes back to the everyday model.** A short question asked right after a hard answer stayed on the stronger, dearer model. Only "tell me more" and the like stay with it now.
- **A long message is not treated as a hard one.** A message too long for this computer went to the Hard model whatever it asked. It goes to the Everyday model when that can hold it.
- **"Background work is still waiting" can be dismissed.** It stays away while the reason is the same, such as running on battery.
- **"Search the web" in your own words searches the web.** After an answer from your own hardware, "please search the web" or "look it up online" stayed there as a follow-up. It now goes to the model that searches, with the conversation. With the AI's web switch off, the same words bring the offer to turn it on.
- **When your own hardware does not know, the question is asked online.** In Online and Offline with a plan, a reply that says it does not know the thing, or cannot look it up, gives way to an answer from the model that searches ("Checking online.." shows meanwhile). Not under the most private setting, not for a health question or a conversation that holds one, and not for a question about your own things.
- **A follow-up no longer goes online where online is not allowed.** After a turn answered online, a short follow-up such as "tell me more" kept that side even when the AI had since been set to Offline Only, when there was no plan, or (for the model that searches) when the web switch had been turned off. It now stays on your own hardware.

### Replies
- **"More detail" under a reply.** When an answer is shorter than you wanted, one press asks the same question again for a fuller answer. It applies to that one reply; the AI's own length stays as you set it.
- **Response Length is now Auto, Short and Detailed.** On Auto the app sizes each reply to the question: a quick fact gets a line or two, a how or why question a few short paragraphs, and a request to explain or compare a fuller answer. A length you ask for in your message still wins. New AIs start on Auto, and AIs that were on Conversational or Balanced are on Auto now; Thorough is now called Detailed. Short keeps replies brief unless you ask for more. Replies on Auto and Short no longer close with a question of the AI's own unless it needs your answer to help.

### Memory
- **A reply is no longer given past conversations that have nothing to do with the question.** When one past exchange was related, every other one the search found came along with it, and a reply could answer from them. Each one now has to be related itself.
- **"Tell me more" no longer brings up the other times you said it.** A message that only carries the conversation on is looked up together with the question before it.
- **A follow-up is answered from the conversation you are in.** The AI is told to use a past exchange only when it is about the same subject, so a question that continues this conversation is no longer answered from another one.
- Asking about something memory already holds no longer keeps it a second time.
- **A greeting is answered as a greeting.** "Good morning" or "thanks, that's all for now" could be given past conversations, and the reply brought them up. A greeting or a thank-you is no longer searched in memory.
- **An answer the AI gave is not kept as something you said.** A fact it answered with, or a piece it wrote for you, could be kept as a memory item. Memory keeps what you decided or told it. A plain question about the world, or a thank-you, no longer leaves an item behind either.
- **A follow-up stays with the conversation.** After a question that had nothing to do with your past ("How do airlines price cargo?"), a follow-up such as "and who sets the threshold for free delivery there?" could be given an old conversation of yours that shared its words, and the reply mixed the two. A follow-up that points back at the conversation now gets memory only when the question before it did.
- **An export says what memory did.** Under each reply, a conversation export lists what memory gave it (the day and message of each past exchange and how close it was, never its text) and what was kept from the exchange.
- **A plain question goes to the model plain.** Once memory held anything, every question carried a note saying nothing related was found, even "What is 12 times 12?", and a small model could answer a follow-up with "no record". The note now goes only with a question that may be about your own things or your past, where it keeps the model from guessing.
- **A greeting is not told the date.** Small models sometimes answered "Good morning!" with today's date. Every other message still gets it.
- **A reply that is all thinking is asked again.** A small model could spend its whole turn thinking and leave no answer. The app now asks once more with thinking off, and you see the answer.
- **An ask for the web is not looked up in memory.** "Please search the web" was searched together with the question before it and brought back past conversations in which a search had been asked for.
- **The Memory page has a menu beside its title.** "What an online AI is sent", "What changed in the update" (for people who had memory before the update) and "Delete all memory" moved there from the small links at the bottom of the page.

### Online models
- **Mistral Large 4** is in the online catalog: Mistral AI's flagship, based in France, with our requests run inside the EU. It reads pictures and has a 1M context.
- **A request the model's provider refuses now stops at once in a project, on every AI.** An AI set to one online model used to send the same refused request up to fifteen times before saying so; only AIs that choose their model automatically stopped. The turn now ends with what to do, in plain words.

### Offline models
- **A loaded model no longer makes a small graphics card look larger.** Where the driver's figure for free memory did not fall when a model loaded, the room handed back for that model was added on top, and a model too big for the card could be marked as fitting it. The figure is now held to the card's own size.
- **A newer engine for offline models** (llama.cpp build b13735, from v1.1.1). It is needed for Muse Glimmer 1.5's picture input and brings upstream fixes and speed work for models that split between the graphics card and memory. The optional NVIDIA engine is updated with it.
- **Muse Glimmer 1.5** replaces Muse Glimmer in the offline catalog: Meta's second release of its agent-first model, in the same two sizes, with its picture part and a small draft model that speeds up replies. A Muse Glimmer file you already have keeps working.
- **An effort setting a model does not take no longer fails a turn.** Some models accept only certain thinking levels; a tool or project step that asked such a model for another one could fail the turn or set it thinking at its longest. The nearest level the model takes is now used.

### Conversations
- **Copy an answer.** A Copy button under each answer puts its words on the clipboard, without the model's thinking.
- **Export as plain text.** The export dialog offers Markdown (.md) or Plain text (.txt).
- **An export says clearly where it went.** The "Saved to" line is marked, brought into view, and has a "Show in folder" button.
- **An export no longer fails where no Downloads folder is set up.** One is made in the home folder.
- **A conversation deleted on one computer stays deleted on your others.** The computer's backup went on listing a deleted conversation, so your other computers kept showing it as a copy, and it could show again where you deleted it. A computer whose last conversation was deleted could not write its backup at all. Each computer now also keeps a note of what the others deleted.
- **Imported conversations appear on the Memory map at once.** Added to an AI while the map was open, they did not show until the map was opened again.
- **Importing is one step.** The Imports card asks which AI should have the conversations before you pick the file, then reads them and adds them in one go. Before, a file that was read looked finished while a second button still had to be pressed.
- **An import says where it went.** When it finishes: "753 conversations from Perplexity are now in (your AI)", with links to see them in Conversations and on the Memory map.
- **Imports can be found from Settings and from Conversations.** Settings has an Imports section, and the Conversations page has an Import button. Imports itself stays in Add-ons.
- **Imported conversations reach the Memory map on a laptop held at a charge limit.** A battery kept at, say, 60 percent reports that it is draining while the charger is in. Your Own AI took that for running on battery and left the imported conversations unread, so they never showed on the map (Linux). A connected charger now counts as plugged in, and an import's conversations are shown on the map and in search at once, on battery too.
- **A wireless mouse no longer makes a Linux desktop count as on battery.** Background work such as reading conversations into memory waited for no reason.
- **Background work that has waited a day says what it waits for.** The line in the activity list said it runs "when you step away" even when the reason was the battery or memory.
- **Dates in an attached spreadsheet are read as dates.** A date or time cell reached the AI as "[unsupported]".
- **The project's name in the header answers the pointer**, like the buttons beside it.
- **A project answer is no longer split by a second "Thought" row** when a model's last thinking and first words arrive together.

## [0.9.7] - 2026-12-16

### Highlights
- **The project in the header.** The header shows the project's name
  alone. Its menu is the project at a glance: where it is, a button
  that opens the folder in your file manager, its recent conversations
  with the AI that took part, its memory, and Close project. (Projects)
- **A server of your own that asks for an access key.** Settings,
  Engines, Your own server asks for a key only when the server wants
  one. (Your own server)
- **Up and Down in the message field** step through what you sent in
  the conversation. (Conversations)
- **Project memory from Claude Code.** The notes Claude Code keeps
  about a project can become that project's memory here, and follow
  the notes as they change. (Imports)
- **A deleted AI stays deleted on every device.** (Your AIs)

### Projects
- **A project your model has no room for says so plainly.** When the
  offline model in use cannot hold a project on this computer, the turn
  is not sent and says why, with a button for a model on this computer
  that can run it, or the way to one. Before, the engine's own error was
  shown in red. On Auto, project work also passes over a model that has
  no room here when another one does.
- **The project's name, and one menu for the rest.** The header no
  longer repeats the folder's path and the permission choice. The menu
  shows the path, Open folder, recent conversations (pick one to go on
  with it), the rules file and skills the project brings, Project
  memory and Close project.
- **New project.** With no project open, the menu starts with a New
  project button and lists recent projects by name. A line says what a
  project is until you have made your first one.
- **Simple stays Simple.** With the Simple view chosen, a working box no
  longer shows as Detailed for a moment before it settles.
- **A refused request is not sent again.** When an online provider
  refuses a request itself, for example a file it cannot read, the turn
  stops at the first refusal with the reason. Before, the same request
  could be sent up to 15 times.
- **A file too large to read at once is not shown as a failure.** When
  the AI asks for more of a file than one read can return, it is told
  how much fits and reads it in parts. That step used to show in red
  as "Failed" with a Try again button; it now says "too large to read
  at once" and carries on.
- **One model call fewer on every project turn.** After each reply
  the helper asked the model for a summary of the turn that the app
  never showed. That call is now off.
- **Projects helper 0.5.0.** How much of a file the AI can read in one
  go now follows the model: a model with a large context window reads
  large files whole, and a small one is told how many lines fit. The
  helper's own dependencies are refreshed, which closes 23 known
  advisories in them.

### Your own server
- **An access key.** If the server asks for a key, the app asks you for
  it, keeps it on this computer and sends it with every call. A changed
  key is replaced without disconnecting. Thanks to AlchemicalSpiralizer,
  whose contribution showed the need and the shape of this.
- **Which addresses the app connects to.** An https address is taken
  anywhere. A plain http address is taken on this computer and on your
  own network, and turned away across the internet, where what you send
  could be read on the way. A server connected before this rule keeps
  working, and its line says that it is not private.

### Conversations
- **Up and Down in the message field.** Up steps back through what you
  sent in this conversation, Down steps forward, and Down past the
  newest puts back what the field held.

### Imports
- **Project memory from Claude Code.** Add-ons, Imports, Claude Code,
  Options has a new switch, "Project memory too", off until you turn
  it on. With it on, each note Claude Code keeps about a project
  becomes an item in that project's memory here, for every AI that
  works in the project: the whole note when it is short, its own
  one-line summary when it is long. The whole notes are also kept as
  documents of the AI the sessions go to, so their full text is found
  when a question touches it. A note edited in Claude Code changes its
  item, a note deleted there closes it, and an item you corrected or
  forgot here stays as you left it. Claude Code's folder is only ever
  read. Codex keeps its memories per person and OpenCode keeps none of
  its own, so there is nothing per project to bring from them.
- **Projects from your other tools are in the project list.** A folder
  that Claude Code, Codex, Cursor or OpenCode has worked in shows in
  the header's project menu once you bring that tool's sessions in,
  when the folder is on this computer.

### Your AIs
- **A deleted AI stays deleted on every device.** Deleting an AI on one
  of your devices now removes it, and its conversations, from your
  other devices when they next connect. Before, another device that
  still had the AI could bring it back. An AI deleted before this
  version, and brought back that way, needs deleting once more.

### How it looks
- **The startup screen follows your theme.** It shows the app's own mark
  in your highlight color, on a light or dark background as you chose.
- **Long replies are easier to read.** Every heading level is drawn as
  a heading, numbered lists line up on one edge, words in code marks
  read as labels, addresses are links in your highlight color, and
  lines stop at a comfortable width. The dark theme's text is a little
  softer.
- **An AI's picture keeps showing in a conversation.** A conversation
  opened just after the app started could show a broken picture a
  minute later.
- **A reply that was all thinking and no answer says so in plain
  words.**

### Online models
- **A long wait says it is a long wait.** When an online model has
  sent nothing for half a minute, the working line reads "Still
  thinking. A large request can take a minute or two." in place of
  "no reply yet".
- **GPT-6.3 Astra is the built-in choice for hard, agent and plan
  work** when the app has no newer catalog to go by.
- **Pictures a tool returns reach the online model.** In a project, a
  picture that came back from a tool is now passed on in the form each
  provider takes. This one needed no update: it was fixed on our side.
- **A sign-in that has run out renews by itself.** With Flowsta Vault
  open, the app signs in again through the Vault with nothing to
  click. With the Vault closed, the app shows you as signed out and
  the chat's Sign in button leads to the sign-in steps. A device you
  unlinked on your account page stays signed out until you sign in
  again. Before, the app kept asking with the old sign-in and still
  showed you as signed in.

### Offline models
- **One unreadable file no longer hides every model.** A model file the
  app cannot read (for example a link to a drive that is not plugged in)
  made the whole models folder read as empty. It is now passed over and
  the rest are listed.

### Updates
- **On Windows, some installs on a second drive still cannot update
  themselves.** Install new versions from the download page, over the top
  of the old one. A fix is planned for the next release.

### Security
- **Spreadsheet reader updated** (RUSTSEC-2026-0628: a crafted
  spreadsheet could crash the reader or exhaust memory).

## [0.9.6] - 2026-12-10

### Highlights
- **Your own server takes part in chat.** If you connect a server of
  your own (another computer running a model), Auto now sends a chat
  question to it when its model is stronger for that question, and
  Settings shows a "Your server" choice: Auto, This computer, or Your
  server. The choice appears only while a server is connected. (Routing)
- **A new choice for people with a plan: Hard and up-to-date only.**
  Hard questions and questions that need today's information go online.
  Everything else stays on your own hardware, your computer or your
  server. (Routing)
- **Memory is quicker to catch up and quieter.** A conversation you just
  finished can be found from the next one at once, and what you kept
  about yourself goes with a question only when it bears on it. (Memory)
- **Qwen4-35B-A3B joins the catalog.** The engine moves to llama.cpp
  v1.1.1, which this model needs. (Models)

### Routing
- **Your server in chat.** With Auto, a question goes to your server
  when its model is graded clearly stronger for the task, or, with
  Prefer fastest, when it is about as strong and faster. "This computer"
  never asks the server. "Your server" sends every offline chat question
  to it while it answers and its window holds the work. The reason for
  each choice is shown as before.
- **Hard and up-to-date only.** A fourth position beside Online-first,
  Balanced and Local-first. With a server connected, an everyday
  question goes to the server when it is the stronger of your own two.
- **An everyday question stays on your server when it is as good.**
  With Balanced, a question the everyday online model would take stays
  on your server when the server's model is as good for it.
- **The Engines panel says where to steer it.** It names Settings,
  Routing, Your server, and says so when a server's model is one the app
  has no measurements for.

### Memory
- **A turn you just had can be found at once.** A conversation is known
  to search from its first message, a turn recorded on this computer is
  read into the index first, and a question waits up to two seconds for
  it. Two messages found side by side in a short conversation are given
  as one exchange.
- **What you kept about yourself goes only with a question it bears
  on.** Your name and the lines you kept no longer ride along with every
  question, so a small model no longer works your workplace into an
  answer about code. Your name is used to greet you or when you ask what
  the AI knows about you.
- **An earlier exchange is dated by the day where you are.** It was
  dated by the day in UTC, which could be a day off in the morning or
  the evening.
- **No Remember button under every reply.** Conversations are found by
  search without it. Saying "remember that" and Remember on selected
  words both stay, with the Kept line and Undo.
- **Recent conversations stand on the Map.** The four most recent
  conversations with no project are circles of their own, named and
  dated. A place with more than four conversations opens into its own
  map: its twelve most recent one by one, and older ones by month.

### Models
- **Qwen4-35B-A3B** (Alibaba's Qwen team) is in the catalog with its
  vision file. It is a large model in three parts, offered on computers
  with 48 GB of memory or more. On 32 GB it runs, with almost no memory
  to spare.
- **Nemotron 3.5 Bolt E4B downloads again.** NVIDIA replaced the file
  on 2026-12-04 and the earlier link stopped answering. The catalog
  points at the new file, which we measured again: the same results as
  before.
- **A model in several parts is sized by all its parts** when the app
  decides how it fits and how much of it goes on the graphics card.
- **Results from a graphics card on Windows** are in what the catalog
  shows for LFM3 1.7B and Qwen 3.5 4B, and in Inkling 2 Mini's answers
  from memory. Qwen4-35B-A3B was measured there too: 33 of our 36
  questions right, and 45 of 46 answers from memory good.

### Reading documents and pictures
- **Scanned-document reading downloads again.** The maker of the two
  small files it needs took them off his own address, so turning it on,
  or installing the document reader, ended in a refused download. Your
  Own AI now gets them from its own release page. If you already have
  them, nothing changes.

### Under the hood
- The engine is llama.cpp v1.1.1 on every system.
- A report made in Help and diagnostics also leaves out a file name of
  your own when the engine cut it short.

### Fixed
- **A plain question after a report gets a plain answer.** A short new
  question asked after a report was sometimes answered as another
  report, and a keyword found inside a longer word could change how a
  question was treated. A keyword now counts only at the start of a
  word.
- **A report no longer shows the model's thinking as the reply.** On a
  model that thinks on every turn, about one report in five came out as
  the model's plan. Seen on Qwen 3.5 4B Opus-distilled.
- **A reply that puts what memory gave it in its own words has the
  Memory line under it,** as a reply that quotes it does.
- **A reply set in from the margin reads as text,** not as a block of
  code.
- **Verify sources reads a list the model wrapped in a code block.**
  With Qwen4-35B-A3B it found nothing to check.
- **A large model in several parts loads with care when the graphics
  card does not answer.** The app asks the card again, and with no
  reading keeps most of the model in main memory. Before, the whole
  model could be sent to the card and the computer ran out of memory.
- **A model in several parts gets its fingerprint,** so its measured
  results show on its card.

## [0.9.5] - 2026-12-04

### Highlights
- **Memory is rebuilt: your AIs can search every conversation you have
  had.** When you ask something, Your Own AI searches all your
  conversations on this computer and gives the AI the closest messages
  with your question, so it answers from what was said, with the date. A
  line under the reply opens exactly what memory gave it. (Memory)
- **You can see your memory as a map.** Each circle is something your
  AIs can draw on: a subject memory has kept, a project, your
  conversations, a folder of documents, a skill. A bigger circle holds
  more, and a line joins subjects that come up together. Press a circle
  to see what it holds, correct it, move it or forget it. (Memory)
- **New models, chosen by what we measured.** MedGemma 2 (Google's new
  medical models, in two sizes), Inkling 2 Mini, Spark-X2.6-4B, LFM3 and
  LFM3 Vision, LFM2.5-24B-A2B and Nemotron 3.5 Bolt E4B join the
  catalog. Auto now picks among your installed models by how they did on
  our own tests, each model's card shows those results, and two models
  stay ready at once when your computer has room. (Models)
- **A new look.** A cleaner design in both themes, with Light, Dark or
  Auto. Pick your highlight color from seven, and one mark shows whether
  your AI is thinking, writing or loading a model. (How it looks)
- **Your Own AI updates itself.** It looks for a new version when it
  starts and every few hours, downloads it in the background, checks that
  it is the file Flowsta signed, and installs it when you choose Restart
  to update (or when you quit, on Windows and macOS). It is on from the
  start; the switch is in Settings. (Updates)
- **Your history moves to the new version of the network it is built
  on, by itself.** Your AIs, conversations and memory are records signed
  by you and kept on your own computers, built on Holochain, so nobody
  can move them for you: Your Own AI moves them itself, on this computer,
  to Holochain 0.7.1. There is nothing to do, the app stays usable while
  it runs, and nothing is uploaded again. A computer still on 0.9.0 stays
  in sync with an updated one until it updates too. (The move)
- **Background work waits for your computer.** Reading your folders,
  document cards, tidying memory, learning from imports and file checks run
  when other programs leave the processor alone, memory is not short, the
  computer is on mains power and you have stepped away for a few minutes.
  What you ask for never waits. (Your computer)

### Memory
- **Every conversation can be found.** Your conversations are read into
  an index on this computer, newest first, and Memory says how far it has
  got. Each question is searched before the AI answers, a short follow-up
  together with the question before it, and the closest messages are given
  to the AI with their dates.
- **You can see what memory gave.** The line under a reply opens the
  messages that were given for it, each in its conversation.
- **An address the AI made up is not kept.** An item an AI keeps after
  a conversation is held back when it quotes an email or web address you
  wrote nowhere in that conversation. You can still keep it yourself.
- **When memory holds nothing on it, the AI says so.** It can then look
  further: press Dig Deeper under the reply, or ask it to look further,
  and everything the search found is given.
- **Remember, where you are.** Press Remember under a reply, select words
  and keep only those, or say "remember that" in the chat. A Kept line
  shows what was kept, with Undo. "Forget that" and "that's right" work the
  same way.
- **An AI can keep what you settle.** When you state a decision, the AI
  may keep it. What an AI kept is marked as its own until you confirm it,
  and it is listed in Recently with Undo. You can turn this off.
- **The Map shows your conversations too.** Conversations held in a
  project are counted on the project's circle; the rest are one circle
  for each place they came from, such as "In Your Own AI" or "From Claude
  Code". Press one to see the conversations and open any of them. A
  circle with a second ring opens: a project opens into its own map.
  When there are many subjects, the most recent twenty are shown and the
  rest are under Earlier. The List holds the same.
- **Folders of documents and skills are on the Map.** A folder you gave
  an AI is a rounded square sized by its documents; a skill is a diamond.
  On one AI's map you see what that AI has. On the map of all your AIs
  you see everything, with the only-for-one-AI ring on what not every AI
  has. Press one to see what it is and which AIs have it.
- **A folder of notes opens into its own map.** It shows the notes that
  are linked with the most others, sixty at most. Press a note to see it
  with the notes it links to and the ones that link to it, or find any
  note by name. The links are read from your notes as they are: wiki
  links and Markdown links to another note. A folder whose documents do
  not link to each other opens with its documents and says so.
- **The Memory page has four boards.** Map shows what is kept, by
  subject: press a subject to see what it holds, name it, correct an item,
  move it, forget it, or see where it came from. Recent lists every
  change, with Undo. Open lists what conversations left waiting. Rules
  holds what your AIs are always given.
- **Open keeps track of what is waiting.** The oldest is first. When a
  later conversation reports one done, it moves under May already be done
  and nothing is closed for you: choose Done or Still waiting. Saying
  "that's done" in the chat marks it done, with Undo.
- **Rules.** A rule you add is given with every answer. The second time
  you give the same instruction, Your Own AI offers to make it a rule; No
  stays No. A rule can be for one AI or for all of them, and a project's
  rules can be saved as AGENTS.md.
- **You choose who can use what.** An item or a subject can be for all
  your AIs or for one AI, what is kept in a project is for that project,
  and a conversation can be for all your AIs or for one. A conversation can be kept out of memory, with the
  button on it or by saying so; it is listed under Not used, with Use
  again.
- **Deleting says what goes.** Deleting a conversation or an AI says how
  many kept items go with it. Delete all memory takes every kept item and
  subject and leaves your conversations and rules.
- Documents and notes in the folders you gave an AI are found by the same
  search as conversations.
- Passwords, keys and tokens found in your conversations are masked
  before anything from memory is given to a model.
- What you had in memory before this version is carried over when you
  update.
- Memory is in your Vault backup and comes back when you restore, and it
  is the same memory on every computer of yours.

### Answers from memory
- **A general question is answered as a general question.** When nothing
  in your conversations is related to what you asked, memory's results
  are no longer put beside the question, so a model no longer replies
  that it "found nothing" to a question like the capital of France. Asked
  about your past with nothing related found, it says it searched and
  found nothing.
- **A question about your past goes to a model that is good at it.** Each
  model is measured on answering from memory. When memory has something
  for your question and the model in hand is measured poor at this, a
  clearly better installed model answers that turn, and the reply's note
  says so. A model nobody has measured is left as it is. A Mac goes by
  results measured on a Mac where there are some.
- **Project work skips a model measured unable to do it,** when another
  model that can is installed.

### Conversations
- **Every conversation is in one place.** Conversations is a page of its
  own: all your AIs' conversations together, found by title or by the
  words inside, narrowed by AI or by where they came from, selected and
  deleted. The line that matched shows under each title. Open it from
  the conversations drawer, which now has a find box of its own.
- **The record is one conversation.** Opening a conversation's record
  shows that conversation alone: every message as it was saved, and where
  each reply came from. All conversations is one press away.
- **Very long conversations open.** A conversation of many thousand
  messages, such as an imported coding session, opens on its newest
  messages in a few seconds; earlier ones come in above as you go up.
  The first time, before its words are kept on this computer, it finds
  and shows its newest messages while the rest is read behind.
  Before, a conversation past about six thousand messages could not be
  opened, and memory could not find anything said in it.
- **The view follows the reply, the same way in a chat and in a
  project.** A question you send goes to the top of the page with the
  reply starting under it. A reply shorter than the page moves nothing.
  Once it is longer, the view follows it, with its newest words just above
  the box you type in, whatever the size of the window. Scroll up to read
  and you are left there; come back down and it follows again. A project
  no longer jumps back to your question when its work ends, and switching
  Simple and Detailed keeps the end in view.
- **A conversation opens on its end**, with its last message just above
  the box you type in, and stays there while its project opens. One
  opened from a memory or search hit opens on the message that was found.
- **A project's controls sit under the box you type in.** A ring shows
  how full the AI's context is: it fills in your highlight color, turns
  amber as it gets close and red when it is nearly full. Press it to see
  the figures, to compact now, or to switch off compacting by itself (a
  project's context is summed up at 85% full, with the earlier work kept
  on file for the AI to read back). Beside it are the project's
  permissions, the same ones as in the header's project menu, and the
  Simple and Detailed switch, moved here from the working box.
- **A conversation opens its project.** Opening a conversation that was
  held in a project folder opens that project, in place of the one that
  was open. It asks first only while the open project still has work
  running. This now works for imported sessions too, on any of your
  computers where that project's folder is.

### Imports
- **Imports has its own place in Add-ons.** The import card has moved
  there from the Memory page.
- **Realtime sync for Claude Code, Codex, Cursor and OpenCode.** Your
  Own AI can bring in your sessions from these tools and keep them in
  sync as you work there: when a session has paused for two minutes,
  what it added is brought in. The other tool is only read. The
  conversations go to the AI you pick, all your AIs can find them in
  memory, and they follow you to your other devices. Nothing is read
  until you turn it on.
- **Import once** brings in what is there now and stops.
- A session that has grown since it was imported gets only what is new.
  Closing the app in the middle of an import loses nothing: it goes on
  from the same message the next time the app opens.
- Options, one step behind the row: which AI the conversations go to,
  only what you said, and which projects to bring in.
- A session is marked with the project it was started in, with nothing
  written into that folder.
- An import now brings in your messages and the assistant's replies
  unless you choose only what you said. Commands, file contents and
  other tool output are never imported.

### Reading documents and pictures
- **A document reader you can add.** An optional 1.4 GB download
  (Add-ons, Components) that reads photos of documents, tables and forms,
  and scanned PDFs, far more accurately than the built-in reader, which
  can misread figures and pull table columns apart. It is slower: a page
  takes from 20 seconds to over a minute. It runs on your device.
- With it installed, a picture you attach that is mostly text is read as
  a document, so a model that cannot see pictures can still answer about
  it. A photo of anything else stays a picture.
- The Projects helper (Your Own AI Build) follows the app by itself. It
  downloads once you have a model, and is replaced by itself when an
  update of the app brings a newer one, so there is no "Update available"
  to press. If you remove it, it stays removed until you ask for it. A
  project you open while it is still downloading opens by itself when it
  is in place.
- NVIDIA engine: after an update that brings a newer engine, the app
  fetches it by itself as it starts, and your model loads on it when it is
  in place. Before, models ran on the standard engine until you pressed
  Update. If the download is slow, the model loads on the standard engine
  and moves across when the engine arrives.
- An update can bring its NVIDIA engine and its Projects helper with it:
  when a release names them, the app fetches the ones you have before it
  offers "Restart to update", each checked against the release's signed
  list, so the new version opens complete. A slow download does not hold
  the update back.
- The Projects helper is now a signed program on Windows and macOS (Your
  Own AI Build 0.4.4), and from this version it is installed by itself
  there too.
- A program that requires a tool call gets one from every offline model.
  When a model answers in words instead, the app asks once more with the
  answer held to the tool's own shape. Smaller models used to answer in
  words most of the time (the Projects helper relies on this for its
  structured answers).
- The welcome steps show the Work set first, already applied, with
  Personal beside it. Coming back to that step now shows the set your AIs
  are, and the three cards keep their order.
- On a second computer, the welcome steps can no longer change the AIs you
  already have. A starter that has never been talked to there gives way to
  your existing AI in its place, whatever was chosen or renamed in the
  welcome steps; one that has been talked to stays its own AI beside
  yours. Before, a set chosen or a name typed on the second computer could
  replace the name, personality and picture of an AI on the first.
- "Used Your Own AI before? Sign in to bring your AIs here." in the welcome
  steps, shown only when Flowsta Vault is running on the computer.
- Restoring from the Vault onto a computer whose welcome steps chose the
  Work set gives three AIs, not five.
- Two AIs are never joined on a guess. When two look like the same AI
  (a starter you used on a computer before signing in, and the same
  starter on your account), the app says so once, with how many
  conversations each holds, and asks: Merge them, or Keep both. Merged,
  you see one AI with both sets of conversations and both memories, with
  the skills and tools of both; nothing is deleted, and "Separate them
  again" on Your AIs brings the other back. Kept apart, a small tag
  beside each name says where it is from. Your answer reaches your other
  computers, so you are asked once. Before, a starter left with its
  seeded name was joined to your account's by itself.
- The memory model follows the first model on every path. It was skipped
  when the first download was joined part-way or resumed after a restart.
- Quitting while a document is being read stops the reader with the app.
  Its engine could stay running, holding memory, until the next start.
- Linux: quitting no longer brings up the desktop's crash report dialog.
  The page's own process could fail in its clean-up a second after a
  clean quit; the app now ends it as its last step.
- **Up to four images on one message.** Two or more images on one
  message no longer stop the engine.
- The built-in scanned-PDF reader's card says Installed once it is, and
  it is listed in Settings, where it can be removed. It kept offering
  Download before.

### Online models
- Each online model says who serves it and where that company is based,
  and who made it when that is someone else, on its card and in the model
  pickers.
- GPT-6.2 Astra and GPT-6.2 Sol (OpenAI) are in the catalog. GPT-6.2 Astra
  takes hard questions, agent work and plans where an earlier OpenAI model
  did.
- **A project keeps going when an online model is busy.** When an Auto AI
  sends a project step to an online model and that model is busy, times
  out or is not available, the step goes to the next model that can do
  the work, and the routing note says which model took over. Before, the
  turn stopped with the error. A model you picked yourself is never
  swapped.
- Kimi K3.1 Pro (US) replaces Kimi K3 (US), and DeepSeek V4.1 Flash
  (Ultra-fast) is in the catalog. The Ultra-fast model may be served from outside the US,
  so automatic routing does not use it unless you turn it on.

### Updates
- The update is checked twice before it installs: the release is listed
  in a manifest signed by Flowsta, and the download must match both its
  signature and the size and fingerprint the manifest names.
- Windows: when the NVIDIA engine finishes installing after an update, a
  reply that is being written finishes first. The engine used to restart
  under it.
- Windows: the update's installer waits for the program file to be free
  before it writes it. It could stop at "Error opening file for writing".
- The Projects helper is v0.4.4 (security updates to the libraries it is
  built with). Its download is checked against the fingerprint this
  version of Your Own AI was built for before anything is installed.
- On a metered connection (a phone's hotspot, a capped plan, macOS's Low
  Data Mode) the download waits until you have stepped away and the
  computer is calm. On battery it downloads as it does on mains power.
  It never runs while memory is short.
- On Linux, installing asks for your computer's password.
- A copy installed with the Windows Installer (MSI) says when a new
  version is out and does not replace itself.
- "Restart to update" does not wait for a Vault backup when nothing has
  been written on this computer since the last complete one, also when
  the app was closed in between. On a long-used profile that wait was
  several minutes, or the full fifteen.
- A Vault backup no longer lists the conversations of an AI nothing was
  written to since its last backup, and starting the app no longer
  counts as a change. On a long-used profile each backup spent minutes
  listing every conversation, also when nothing had changed.
- Each Holochain version the app ships is set aside in the app's data
  folder (about 45 MB), so a later version of Your Own AI can still open
  what an older one wrote, with no download.
- Setup no longer asks about updates; Settings has the switch.
- Restart to update backs up to your Vault before it installs, and does
  not make you wait for a backup that has nothing new to save. When one
  finished in the last ten minutes and nothing was written since, the
  update goes ahead. When one is still running, the update waits for it
  (up to 15 minutes) and says so, and does not start a second one after it.

### The move
- **Opening Your Own AI no longer adds a record to each AI's history.**
  Every start wrote one small permission record per AI, which then had to
  sync to your other devices. Your Own AI now signs with each AI's own key
  and writes nothing at a start.
- Each computer moves its own history in the background, a little at a
  time, and carries on where it stopped after a restart or a power cut,
  with nothing lost or doubled.
- Nothing is removed from the earlier version. Its background service
  keeps running while any of your devices still needs it, then stops by
  itself, and starts again if one of them comes back.
- Once the last of your devices has moved, the earlier version's
  background service stops soon after, on a computer in constant use
  too. Its last check looks only for what your other devices wrote.
- Settings > Devices names a computer that is still on an older version
  of Your Own AI (with How to update), and one that is still moving. For
  a computer you no longer have, Stop waiting for this computer; its
  conversations stay here. The wait starts again only when that computer
  writes something new.
- Backups, restores, imports and joining a computer that you used before
  signing in all work during and after the move. Backups keep their
  names, so the history is not uploaded again.
- The new version's key store and records are protected with a secret
  made for this install.
- A computer with more AIs in use than the new version can take yet (about
  forty) keeps using the earlier version for now, and Settings > Devices
  says so. Everything keeps working there.
- The move waits while you read or write a conversation and carries on
  when you stop, so opening and sending stay quick while it runs. It does
  not wait for the computer to be idle, so it finishes on a computer in
  constant use. Settings > Devices shows which AI it has reached.
- An AI with a long history stays quick to write to and to open, and a
  long history reaches your other computers. The Holochain 0.7.1 that
  ships with Your Own AI is built by Flowsta from the official source
  with six fixes: five for slowdowns that grew with the size of your
  history, and one for a sync between two computers in which history
  more than about half an hour old did not reach the other computer.
  Each is listed, with its measurements, at
  github.com/WeAreFlowsta/holochain-build.
- With nothing to do, the background service rests: 1 to 2 percent of
  one processor core in our tests with twenty AIs.
- A computer where many AIs were made and later removed keeps room for
  new ones.

### Your computer
- Settings > "Do background work only when my computer is idle" (on by
  default). With it off, background work waits only for Your Own AI to be
  idle and the computer to be on mains power, as before. Settings shows
  what is waiting right now.
- The helper models run on half the processor, below your own programs,
  and when the graphics card is full they unload instead of moving onto
  the processor.
- The chat model gives the graphics card and memory back after 15 idle
  minutes when another program uses the card or memory is short. The
  next reply loads it again.

### Devices
- **A computer that replaces one you no longer have brings its
  conversations back.** When you restore on the new computer, Your Own AI
  names the computer that still holds conversations; choose "is gone:
  restore here" and it restores what that computer backed up to your
  Vault.
- A conversation copied from another device becomes this device's own as
  soon as its records arrive, in the open drawer and the open
  conversation, with no reopening.
- A conversation written on another of your computers that has not
  reached this one yet says so while it waits ("Getting this conversation
  from ...") and opens by itself when all of it has arrived. Before, it
  opened blank with a warning. "Open what is here" opens the part that
  has arrived, and the conversations list says how many are still to
  come.
- When Flowsta Vault is locked, a conversation that opens from the Vault's
  copy asks you to unlock it, and opens by itself once you do.
- A conversation started while the background service restarts is tried
  again instead of being dropped.
- The restore at startup keeps trying for about two minutes while the
  background service is still starting.

### Models
- **Two models ready at once, when your computer has room.** When a
  reply goes to a different model than the one loaded (a question about
  your past, another AI set to its own model), Your Own AI used to unload
  one model and load the other, and often swap back on the next turn. Now
  it loads the second beside the first when both fit with memory to
  spare, and neither has to load again. One reply is written at a time.
  The second model is unloaded first whenever memory is short or another
  program needs the graphics card, and on a computer with no room for two
  nothing changes. The header's model name shows the model that is
  answering. Settings, Engines has "A second model kept ready" for
  turning it off.
- **Recommendations follow one order everywhere.** The first model the
  welcome screen offers, the Best for you badge and the Best for this
  computer panel now agree: where the model runs on this computer, then
  how well it does the job at that size, then our own measurements of
  answer quality and of how soon the first reply arrives. Each pick in
  the panel says why it was picked.
- **Auto chooses among your installed models by what we measured.** For
  an ordinary question, Auto now picks the installed model that did best
  on our own tests, where models run on your computer. Models that score
  about the same are told apart by which is clearly faster here, then by
  which is newer. The same choice decides which model loads when the app
  starts, so the first question no longer goes to whichever model was
  loaded last time. Code, images and health questions are chosen as
  before, and so is a model you pick by name.
- **Inkling 2 Mini loads on an 8 GB graphics card.** Both sizes failed
  as "too big" on such a card; they now load and answer. An ordinary
  question is answered directly: the model used to think at its highest
  setting and could fill its whole reply with thinking. It answers on
  the first ask with your conversations beside the question too, where
  it could write nothing the first time and answer only when asked
  again. Two sizes of one
  model also show their file size in the title, so they can be told
  apart.
- Fine-tune: Measure now says so when the model did not load in any
  setup, where it used to finish and look as it did before. A model that
  will not load no longer puts the blame on its Fine-tune settings alone.
- Apple Silicon: the MLX version of Gemma 4 E4B is no longer offered; it
  did not load. A copy downloaded earlier is removed when the app
  starts, so that model's chats are no longer sent to it first. The
  standard version is unchanged. An MLX model that
  stops during a load is now reported at once, not after two minutes.
- **What we measured for a model is on its card.** A model's Technical
  details on the Offline Models page now show how it did on our own
  tests: harder questions, answers from your conversations, project
  tasks, and the memory work it does. A size nobody has measured shows
  nothing.
- New in the catalog: Nemotron 3.5 Bolt E4B, LFM2.5-24B-A2B, LFM3, LFM3
  Vision, Inkling 2 Mini (two sizes, for computers with 24 GB of
  memory or more) and Spark-X2.6-4B from XHToken, a 3.5 GB model for
  computers with 8 GB of memory.
- **MedGemma 2 is in the catalog.** Google's new medical models, built
  on Gemma 4, in two sizes: E4B (5.7 GB, for computers with 16 GB of
  memory) and 26B (17.6 GB, for 32 GB), each with a vision add-on for
  X-rays, skin photos and scans. Health questions on Auto go to it when
  it is downloaded, and stay on your computer. MedGemma 1.5 and 27B stay
  listed. For understanding and preparing questions, not diagnosis.
- A model that has run in full on your graphics card is graded on what
  it measured there. A model estimated just over the card's size was
  marked too large, or "runs slower", on a card it ran on in full.
- A project that cannot be opened for work says why. When the helper
  would not start a session, or did not answer, the project stayed at
  starting with nothing shown. On Windows with a redirected profile
  folder the helper could not find its settings at all, and no project
  session started; the app now tells it where they are.
- The button under a reply that shows which model answered has a name
  for screen readers.
- The engine is llama.cpp v1.1.0.
- Fine-tune: a model's row on the Offline Models page shows a saved change
  at once. A change saved within a few seconds of opening the page showed
  only after the page was opened again.
- **Granite 4.0 Tiny drives projects** (Codes with you), on the evidence
  of a new set of project tasks every chat model is tested on.
- Codes with you picks only from the models that can drive projects.
  Muse Glimmer and DeepSeek V4 Flash are no longer offered for it; their
  descriptions say what they do well.
- Messages of one role in a row are joined before they reach the engine,
  so models with strict chat templates answer where they stopped before.

### How it looks
- **A cleaner look in both themes.** The moving metal on buttons and
  fields is gone. Every field and button has one plain border, the main
  button is white on the dark theme and dark on the light one, cards are
  darker on dark, and the light theme's page is white. Under the pointer,
  a button or field takes a gradient border, and the main button gains a
  soft glow.
- **Pick the highlight color.** Settings, Appearance has seven, from the
  Flowsta symbol: Ocean blue, Blue purple, Cyan, Emerald, Sunset,
  Cyberpunk and Rainbow. It colors hovers, the field you are typing in,
  links, switches that are on and slider handles.
- **One mark for thinking, writing and loading.** Beside a reply's status
  is a dot with two rings, in your highlight color, in place of the old
  animated brain: the rings appear one after the other while your AI
  thinks, ripple outward while it writes, and the outer one turns while a
  model loads. A band of the highlight crosses the status words, which
  now say "is writing.." once the reply has started. The app is lighter
  for it: the old animations and the library that played them are gone.
- **The highlight reaches further.** The dots that pulse while something
  is happening and every download and progress bar use it.
- **A project's working area is plainer.** No border, and "is working" is
  said once, in the reply's action bar. When the work is done, what it
  came to ("3 steps · 1 m 25 s · 8.8k tokens", and the files changed) is
  on the left of that bar.
- **The activity tray shows the AI's own picture** on a reply still
  running, waiting or finished, with a small mark for how it stands.
- **Light, Dark or Auto.** Auto is light or dark, whichever your computer
  is set to, and changes with it. A new install starts on Auto; an
  existing one keeps the theme it has.
- **Settings keeps its header in view.** The header, the page's title
  with Back and the section list stay put while the sections scroll.
- The buttons under a reply are evenly spaced; the Memory one sat against
  its neighbor.

### For developers
- `POST /v1/documents/read` returns the text of a scanned PDF or of a
  picture of a document, read on this device. Send the document itself
  as base64; up to 40 pages a request.
- Chat requests that carry pictures can be up to 48 MB, and pictures that
  are mostly text are read by the document reader when it is installed.
- A tool named in `tool_choice` is the only tool the engine is given, so
  the model cannot call a different one.
- `X-Your-Own-AI-Memory: off` works in persona mode too: the AI keeps its
  personality and answers with nothing of what it remembers about you.
  Before, only agent mode honored it.
- A chat request with a reply limit of 1,024 tokens or fewer is answered
  without thinking by an offline model, so the answer fits inside the
  limit. Before, a model that thinks first could spend the whole limit
  thinking and return no text. A request that sets `reasoning_effort`
  (or any other reasoning control), or that offers tools, is sent as you
  wrote it.

### Diagnostics
- The truth matrix checks memory on a made-up history: that the search
  finds each answer, and, for each offline model, whether it answers from
  what it was shown and how long it takes to read it.
- The truth matrix asks twenty-four quality questions (was ten), measures
  each model's first reply, and ends its report with the figures and the
  kind of computer it ran on. The text beside it in Settings is shorter.

### Linux
- The app's program is `your-own-ai` (was `app`), and the bundled engine
  is `yourowai-llama-server`, so it no longer clashes with Ubuntu's
  `llama.cpp-tools` package.
- **Computers with an NVIDIA graphics card: the window no longer closes
  by itself.** With recent system updates (WebKitGTK 2.52) Your Own AI
  could close seconds after it opened, or show an empty window. The
  window is now drawn in a way that avoids the fault. The AI still runs
  on the NVIDIA card. On a computer whose only graphics card is NVIDIA
  the window itself is drawn by the processor.
- An AppStream entry: GNOME Software lists Your Own AI and can remove it.
- Release builds no longer need the system's OpenSSL, so they run on
  Fedora 45 and others that ship OpenSSL 4.

### Security
- **The local endpoint answers only requests addressed to this
  computer.** A request without a key is answered when it names
  `127.0.0.1` or `localhost`, and, if a browser sent it, when the page is
  one served from this computer. Programs on your computer are
  unaffected.
- Your Own AI tells Flowsta Vault which app it is on every call, with a
  private token the Vault hands it when you connect (Flowsta Vault 1.8.0
  and later).
- **The truth matrix report is checked line by line** before it is
  written: anything that looks like a name, a path, an address or a key
  is replaced. The report is a file on your computer and is only ever
  sent by you.
- **Memory work stays on your computer whatever model an AI uses.** When
  an AI was set to one specific online model (not Automatic), the summary
  a project session writes into its memory was sent to that online model.
  It is now always written by a model on your computer.
- The background service's admin connection accepts only the address
  Your Own AI picks at each start, so a web page in your browser cannot
  reach it, and its settings file is readable only by you.
- Every Holochain program the build downloads is checked against a pinned
  fingerprint, as are the Windows signing tool and the part that reads
  PDFs. Each release lists the fingerprints of the programs it ships.

### Fixed
- The top of a question's bubble or of an AI's picture could be cut off
  when a question was sent, depending on the size of the window. A
  question now rests a little below the top of the page, the page behind
  the chat is never moved with it, and a question taller than the page
  leaves the start of its reply in view.
- A conversation that could not be read was said to be on its way from
  your other computer, with "Both computers need to be on". That line
  now shows only when its messages really are on another computer; a read
  that fails says it is taking longer than usual.
- The Vault backup gave a conversation it already held three minutes to
  be read again, however long it was. A conversation of many thousand
  messages that had grown could run out of time, and the backup kept its
  older copy. The time is now for each 500 messages.
- A conversation memory's reader could not read was recorded as empty and
  never read again, so nothing in it could be found. It is read again, a
  part at a time, from where the last read stopped.
- A reply that waits for another AI's reply to finish says only that
  ("Waiting for Reeves to finish"). Before, a second line meant for a
  reply that is reading was added to it after a few seconds. The lines
  shown while a reply has no words yet are shorter.
- **A model switch waits for the reply being written, whoever asked for
  it.** Before, only a reply you were watching in the app was waited for:
  a reply to another program through the local endpoint, a project's
  agent, or memory's own work could have the engine ended under it by a
  switch to another model. A reply also checks it still has its model when
  its turn comes, so two programs asking for different models no longer
  get each other's.
- After the engine is stopped or ends by itself, the app no longer names
  the old model as loaded.
- A small model no longer answers a greeting nobody gave. Each
  personality says how it answers "how are you", and some models acted on
  that line in front of the reply to a question about something else
  ("How are you? I am functioning as expected."). The line is now given
  to the model only when your message is a greeting.
- Replies from some Gemma 4 files no longer end with `<eos>`.
- An import is found whole by memory and by the search in The record.
  When Your Own AI happened to read your conversations while an import
  was still being written, it kept only the part written so far. It now
  leaves an import alone until it is finished, then reads it at once.
- A reply from Gemma 4 through the local endpoint no longer ends with
  `<turn|>`. The endpoint now stops at the model's own end-of-turn marker,
  as the app's chat does; the stops a program sends still apply.
- **Older integrated graphics: the chat model loads on the processor.** On a computer
  whose graphics driver the engine cannot use (seen on Intel HD Graphics 4600 on Linux),
  Your Own AI said it was switching to the processor, but the engine still opened the
  graphics device and failed the same way, so no chat model became available. The
  processor path now leaves the graphics device alone.
- A program that requires a tool call from a local model gets one more
  often. Some models write the call as plain text, which came back as an
  answer in words; it is now read as the call it is, and when there is
  none the model is asked once more.
- The diagnostic report shows the end of the last run that did not close
  cleanly. After a crash, the lines that say why were in the run before,
  and the report showed only the newest part of the log.
- Agent mode on the local endpoint (the mode where an outside program
  brings its own instructions) now always carries two ground rules ahead
  of them: never help anyone harm themselves or others, and do not invent
  facts or results. Before, it was the one path with none.
- A report from an online model that thinks by itself is no longer asked
  to think a second time, which made some reports long and repetitive.
- The models automatic routing may use stay as you set them. A switch you
  set to what was the default at the time is now kept, so it holds when
  that default later changes; and a model you switched yourself keeps its
  setting when you change its provider's switch.
- A starter AI that showed twice (on computers linked before 0.9.1) is one
  AI again: one entry in every list, with the conversations and the
  memory of both. Every computer of yours picks the same one, and nothing
  is deleted. An AI you renamed or gave new instructions stays its own.
- **A message sent in a new install's first half minute is kept.** While
  the AIs were still being set up, a message could be answered without
  being saved as a conversation. It now waits in the box and is sent as
  soon as the AI is there.
- **A quick follow-up stays in the same conversation.** Just after a start,
  a second message sent before the first one's conversation had been saved
  was saved as a separate conversation.
- **A computer used before signing in joins your other devices by itself.**
  Its join at the next start was refused while the app was still starting
  and not tried again, leaving a key-conflict warning in Settings. It now
  waits for the start to finish, and the conversations written before
  signing in come across.
- **A second computer no longer lists Veebo, Teresa and Reeves twice.**
  When a computer joined an identity whose starter AIs were made by an
  older version, it kept its own three beside the three that arrived.
  They are now recognized as the same AIs. AIs already listed twice stay
  as they are.
- **The diagnostic report includes Linux crash reports.** On Ubuntu it now
  reads the system's crash reports for Your Own AI, its engine and the
  window's own process: what crashed, when and with which signal. It never
  includes the memory dump, the command line or the environment.
- **"Running on CPU for stability" no longer appears after the app itself
  closed unexpectedly.** Your Own AI moved the AI off the graphics card
  when it had closed twice without a clean exit, whatever the cause. It
  now does so only when it closed while a model was loading onto the
  graphics card. The notice now says what happened ("Running on the
  processor for now") and no longer names the graphics driver as the
  cause.
- **The chat page offers to continue your own last conversation only.**
  With two Flowsta identities on one computer, the start page could offer
  the other identity's last conversation title (never its messages).
  Renames and project folders are kept per identity too.
- **An AI renamed or given a new personality on one device keeps it on
  the others.** An older copy from another device could hide the change;
  the newer copy now wins.
- **Your Own AI no longer stops other programs that use its ports.** When
  another program already listens on port 8080 (or 8091 or 8092), the AI
  engine starts on a free port instead. Before, Your Own AI stopped that
  program to take the port, or, when it could not, sent every message to it
  and answered with empty replies. Only Your Own AI's own engine is ever
  restarted, and nothing is sent to any of the three ports while Your Own
  AI has no engine of its own running there.
- **A long reply appears as it is written.** A reply written as one long
  paragraph used to show nothing until the paragraph ended, which could be
  minutes of waiting on a slow computer. It now reaches the page a few
  words at a time.
- **An empty reply is asked again in a way that gets an answer.** A few
  models sometimes return nothing at all. Your Own AI already asked a
  second time; the second ask now requires the answer to begin with real
  text, and when it cannot be sent the page says so and suggests asking
  again.

## [0.9.0] - 2026-10-22

### Highlights
- **Your AIs on every computer you own.** Sign in with the same Flowsta
  Vault on a second computer and your AIs, their settings and your
  conversations arrive there. A conversation started on one device
  appears on the other; a delete on one removes it from both. (Devices)
- **Memory that knows what kind of thing it is keeping.** Rules you set,
  facts, decisions and what happened in a session are kept as separate,
  dated entries, follow you to every device, and are tidied while the
  app is idle, with Undo for anything it changed. (Memory)
- **Replies keep going when you leave the chat.** Ask, go to another
  page, and the answer is there when you come back; the activity tray
  shows what is still running and lets you answer an agent's ask from
  there. (Working in the background)
- **Web access per AI.** Each AI has its own switch for reading web
  pages, and a reply that needs the web asks once instead of guessing.
  (Web)
- **Signing in is one step at a time.** See plans opens the dashboard
  already signed in, a closed Vault gets an Open button instead of
  "get it", and nothing restarts without asking. (Flowsta)
- **Online models that keep answering.** When a model's provider is busy
  or down, the question goes to another provider you allow; Settings
  lists the models routing may use, by provider, and shows where your
  answers came from. (Online models)

### Devices
- Settings has a Devices section: this computer and your others, a dot
  for each that is reachable right now (green: its Vault unlocked; grey:
  locked, asleep or off), when its last change arrived, and what travels
  between them. A lock on this computer when its own Vault is locked. On
  the first computer it says how to add another.
  Just after a start or an unlock it says it is catching up with your
  other devices instead.
- The check that keeps this device listed for your other devices no
  longer warns about the open fallback servers: the conductor registers
  only with the server it started on, so being listed on a fallback is
  extra reach, said once, not a stalled registration.
- Signing in on another device shows what is syncing in the activity
  tray: your AIs, their pictures and your memory arrive at once, then one
  Restart brings in their conversations.
- One Flowsta identity, several computers: a second device signed in
  with the Vault joins your AIs' private network and picks up their
  conversations, settings, pictures and hand-given knowledge.
- Each AI keeps its first address on every device, so its conversations
  list in one place wherever you open them.
- Settings shows which devices this one syncs with and when it last did,
  or that another device needs the update.
- A conversation from another device opens read-only until it has fully
  arrived.
- A device you used before signing in joins your identity: its
  conversations are carried over. It asks before the restart this needs
  (Restart now or Later).
- When Flowsta's meeting point is down, devices still find each other
  through an open community node.
- A device that drops off the meeting point, for example after a spell
  with no connection, puts itself back within a minute and tells its
  conductor about devices it had not heard of. No restart needed. The
  conductor's logs from the previous run are kept.
- A new or changed AI, or a new picture, reaches your other devices on
  its own. Before, only a conversation carried it across, so an AI you had
  not yet talked to stayed on one device.
- Changes from your other devices show here within a minute or two, not
  five: each minute the app checks what moved and reads only that.
- Your AIs, their pictures, their knowledge and your document cards now
  travel to your other devices as a small object of their own, written
  when they change. The full backup record (every conversation's index,
  your memory) is rewritten at most every ten minutes, and nothing is
  rewritten unchanged. Before, a new AI rode a 2 MB record that changed
  with every conversation, and each rewrite made the other device start
  its copy again.
  Settings' "Back up now" always writes the full record.
  A change to an AI or its picture is backed up after ten seconds, not
  sixty, so it reaches your other devices in about a minute and a half.
- Documents an AI was given on another of your devices are listed on
  this one too, marked with the device they are on. Add the same file
  here and it links itself; until then the document's words stay there.
  Shown as a plain note, not a warning: "On <device>", with "Add the
  file here".
- An AI arriving from another device shows its own picture at once; until
  this device had set the AI up (up to a minute), its card showed the
  character's stock face.
- When you switch identity in your Vault, Your Own AI restarts into that
  identity and opens again. It closed and did not reopen.
- Every request Your Own AI makes to your Vault names the identity it
  belongs to, so a Vault switched to another identity refuses the request
  instead of answering as that identity, even in the seconds before the
  app notices the switch.

### Memory
- Your Memory and each AI's memory page open with a row of faces: You
  (what every AI knows about you), then each AI with how much it keeps for
  itself. Pick a face to see that memory. When an AI remembers something
  while working, the step shows whose memory it went into: every AI's,
  its own, or the project's.
- A note an AI saves for a project that corrects an earlier one (the
  build command changed, say) takes the old note's place; before, both
  stood and the next session read both.
- Project memory lists its sessions: what each one left behind, in its
  own words, with a date. Open one to read it; forget one and the next
  session starts without it.
- A correction replaces the note it corrects, whatever kind the AI
  filed each one under. Before, a "make build" saved as a fact left the
  earlier "make all" command standing beside it.
- Rules, facts, decisions and session notes are separate, dated entries
  in your own network, sealed to you, and they reach your other devices,
  even from a device that is switched off (through its backup copy).
- Your rules lead every reply's memory, ahead of the facts.
- Say "remember this" or correct the AI and it is kept at that moment;
  the remember card says what the new line would replace.
- Projects: a project is the same project on every computer, with "How
  to work here" in the project window and Save as AGENTS.md; a project's
  AGENTS.md leads its sessions.
- Dreaming: while the app is idle (and not on battery) a local model
  dates, splits and tidies your notes. Your Memory shows every standing
  entry and what dreaming changed, with Undo.
- Each installed model is graded for memory work; the best local one
  does it, and a small helper model is offered only when none is good
  enough. No memory work runs on an online model.
- The memory component is now EmbeddingGemma-300M; existing memory is
  re-indexed once, with progress shown on its card.

### Working in the background
- The agent program is v0.4.2: a tool called by its short name (the way
  small models do) is matched to the one tool server that has it, instead
  of failing and being looked up again.
- A command that printed its output and then exited with an error code
  (the last command of a chain, `git status` outside a repository) shows
  as "exit 128" on the step, not as a failed step. Red is for a command
  that printed nothing, timed out or was stopped. The upgrade line counts
  only those.
- The first question in a project on a model this computer runs no
  longer ends with "The agent stopped before finishing": when the model
  was being reloaded with more room, an earlier start of the session
  could replace the one the question was running in.
- Opening a project the AI has no memory of yet answers at once; it used
  to read every AI's whole conversation list first (three minutes on a
  busy install) and forget that it had found nothing.
- A program that asks the AI at `:11435` to call one named tool (the
  OpenAI `tool_choice` object) now gets the tool call from a model on
  this computer; the engine understood only auto / required / none and
  was dropping the request.
- When a model this computer runs gives up on project work - steps fail,
  or it answers a question about the folder without reading it and says
  it has no tools - one line above the input says so, with the way up:
  a bigger model on this computer, or your plan's online models. One
  door for this, in place of the pop-up and the line in the working rail.
  The line comes as soon as a second step fails, while the turn is still
  running; "Let this AI use online models" stops the turn and asks the
  same question again on the online models.
- A model this computer runs that sends nothing for four minutes in a
  project (no step, no text, no command of its own running) is stopped,
  with a note on the turn and the same line above the input. Before, a
  small model could write one file for ten minutes with nothing to say
  whether to wait.
- Replies and agent turns keep running when you leave the chat; coming
  back opens the running reply at once and lands on your question.
- The activity tray lists replies you are not looking at, never repeats
  the page you are on, and lets you allow or decline an agent's ask.
- Resending a question replaces the old answer instead of adding a
  second one.

### Web
- An AI set to Offline Only no longer searches the web: a search is
  answered by an online model, so it follows the model setting, not the
  Web access switch. Reading a page you point the AI at is done on this
  computer and stays with the switch. When a question needed a search,
  the line above the input offers the online models.
- A switch per AI for reading web pages; when it is off, a reply that
  needs the web says so in one line above the message box, with "Just
  this once".
- When one page is not enough the AI reads on or searches once, and can
  offer the Build helper for bigger jobs.
- An agent asks before reading an address you did not give it.
- A question about a page you shared is answered in the chat; Dig deeper
  hands it to an agent with the web allowed.

### Online models
- When an online model's provider is busy, erroring or not answering
  before its first word, the question goes once to a model of the same
  kind from another provider; the reply's model note says which and why.
  An AI set to one online model is never switched: its error offers the
  other model beside Retry.
- Settings › Routing lists the models automatic routing may use, grouped
  by provider with where each is based. DeepSeek, Moonshot AI, Qwen and
  Z.ai start off. A model you pick by name is used either way.
- Each card on the Online Models page has the same switch, a Use for
  menu, and labels for what routing uses the model for.
- A model that is failing for many people right now is left out of
  automatic picks until it recovers, and its card says so.
- Where your answers came from: Settings shows your recent questions by
  where they were answered, and this plan period's online cost by kind
  of model.
- A provider's failure reads as one plain sentence, and Retry asks the
  question once.

### Routing
- A question about now on an AI that can't look things up (Offline Only,
  or no plan) gets one line above the message box saying the answer may
  be out of date, with the way to look it up online on a plan.
- The check for questions that need current information was rebuilt for
  the new memory component and catches far more of them, on every
  routing setting.
- Settings › Routing has two parts, Offline models and Online models.
  Choosing a model, health questions and project work on your server
  show without a plan. The dial's first option is now Online-first.
- In projects, the helper that plans uses the Planning model, and the
  helpers that change files and run tests use the agent's model.
- Offers of online models link to the Online Models page, say the plan
  is optional, and put the offline fix first.

### Flowsta
- See plans opens yourownai.net signed in as you, with this computer
  linked to your plan, and the dashboard says who is signed in.
- With the Vault locked, See plans waits for you to unlock it instead of
  falling back to a separate sign-in in the browser.
- The first time, See plans opens Flowsta's "Share with Your Own AI?"
  page already signed in; Allow takes you to the dashboard.
- When Flowsta Vault is installed but closed, Settings and Online Models
  offer Open Flowsta Vault.
- When you disconnect Your Own AI in the Vault, Settings says so instead
  of quietly signing out.
- The welcome wizard offers an optional sign-in on its last step.
- Clearer sign-in messages that name the fix; the plan card names
  OpenAI and Meta among the online models.

### Engine and models
- llama.cpp v0.7.0 (b11669): the new-model support, leaner embedding
  memory, and the speculative-decoding fixes.
- New in the catalog: NVIDIA's Nemotron 3.5 Bolt (74B mixture-of-experts,
  9B active, 22 GB, 256K context, images; for a 24 GB graphics card or a
  32 GB machine) with NVIDIA's own speculative-decoding draft, and
  Nemotron 3.5 Super VL (120B, 12B active, 1M context, images; for a
  96 GB-plus workstation) with its multi-token-prediction head.
- Background work never loads a model, and loads wait for a reply that
  is streaming.
- Agent sessions load the model once with the context window they need,
  and retry with a smaller one when it does not fit.
- Model downloads use about 30% less processor per megabyte.
- Each model's reasoning setting follows its own template.
- Project work is no longer given to Qwen 3.8 Distilled 2B, which
  answers in words where a tool call is needed; the 4B and 9B still take
  it.

### Fixed
- A model whose template always starts a reply by thinking, with no way to
  turn that off, could spend the whole reply thinking and end there; the
  page then said the response was all internal reasoning. The app asked it
  not to think, but that request never reached such a model. A chat turn
  on one now hands it an empty, already closed thought, so the reply
  starts with the answer. Reports still think.
- Auto could rank a small model by its family's flagship score and pick
  it over a better, faster one on the same computer. A model's size now
  bounds its score: under 3B at most 6 of 10, under 6B at most 7, under
  12B at most 8.
- Gemma 4 E2B graded "runs slower" on a 4 GB card it fills to 1.7 GB: its
  per-layer embedding table, kept in system memory by the engine, was
  counted on the card. It now grades, and ranks, as the model that runs
  fully on the card that it is.
- The app log now records each offline model pick for a chat turn, with
  the score and fit that decided it, and whether the loaded model was kept.
- Going back to the chat page right after watching a reply finish, then
  pressing New, could bring that conversation back with its question
  doubled: the page reopened a reply it should only reopen when it
  finished while you were away, and a read of its records that landed
  after New still wrote the page. Neither happens now.
- A reply you left with New in its first second came back onto the new
  page when it finished, and the activity tray did not list it. The reply
  now stays where it started; the tray says "answered" with Open, and the
  reply keeps its Model, Tokens and Sources when you open it.
- A question in a project or a tools session stopped at "working" with
  nothing sent and nothing to stop it. The turn's bubble went up and then
  the page failed on its next line, before the question reached the
  agent, so no ceiling and no Stop applied. The page's own errors now
  reach the app log as well, so a stop with nothing on screen leaves a
  line that can be read.
- A question could sit at "working" with nothing to stop it: before a
  prompt is sent, the question is embedded to find the AI's documents,
  and when the embedding model stopped answering (a chat model had just
  filled the graphics card and the helpers were being moved) that wait
  had no end. The wait is now 15 seconds at most; past it the question
  goes without document passages, and the embedding server's own checks
  and requests time out instead of hanging.
- AI pictures from another device now show on this one.
- An AI that has no picture on this device takes the one your other
  devices have, and a built-in face never covers an AI's own picture: its
  own picture replaces the face when it arrives, after a restore too.
- After a device joins, your AIs show their own pictures straight away
  (they showed the built-in faces until the page was reloaded).
- The activity tray no longer says "0 conversations" joined your identity
  when none did.
- Project memory saves and reads in well under a second, even for an AI
  with a thousand conversations (it used to take minutes on a busy
  computer), and each AI keeps one memory conversation per project.
- A note the agent saves during a session is no longer written over by
  the session's summary when the project closes.
- A conversation from another device that can't open yet says why.
- A computer that opened Your Own AI before signing in now offers to join
  your other devices, and their conversations arrive after the restart.
- macOS: the window comes to the front once the app has started, instead
  of opening behind other apps.
- Personalities describe how they greet you instead of quoting a line
  the model then repeated.
- Each bundled personality is listed once.
- Welcome wizard: the AI cards keep their order and names while they are
  set up, and step 1 continues a download instead of starting it again.
- A reply lost to a duplicated request ends the turn instead of hanging.
- A reply left mid-way with New is recorded in its own conversation, and
  the next question starts a new one.
- The activity tray lists only replies you did not see finish, and its
  download rows follow every update to the end (an engine download showed
  11% after it had installed). The NVIDIA engine and the Projects helper
  say when they are installed.
- The NVIDIA engine offer and Settings show the real download size.
- The conversations drawer opens quickly with a thousand conversations.
- Online models are named by their catalog name in the model menu.
- Pausing an online model keeps automatic routing from using it, as its
  button says.

### Diagnostics
- The truth matrix's chat, answer-quality, think-switch and sampling legs
  now ask a model exactly the way a chat turn in the app asks it, with the
  same no-thinking shape, so a model the app answers with is not reported
  as thinking first or running out of room.
- The build's closure-order check also fails on a closure that reads a
  signal, store or computed value declared below it, the fault behind
  the stopped project questions.
- The truth matrix report has a Page errors section: the last ten errors
  the app's own screen code threw, each as time, message and code
  location. Never your words: anything that looks like a path or an
  address in a message is blanked.
- Running the truth matrix can no longer run the computer out of memory:
  each test load starts only with room for it (a model graded too big is
  not loaded to confirm it when memory is short), and the app's own model
  waits until the matrix finishes. The Devices section says which identity
  it describes and numbers your other devices; the report names no device
  or identity, so it stays safe to share.
  The helper check uses the routing classifier's real instruction and
  fails when it reads a message as the wrong kind of task. The tool-call
  check loads each model graded for agent work itself, and the computer
  is kept awake while the matrix runs (macOS and Linux).
- The routing classifier and memory extraction answer the same way every
  time: their fixed-form answers are no longer sampled at random, so a
  message is not routed one way on one run and another way on the next.
- The routing classifier tells everyday uses of words like debug, code,
  script or bug (a sourdough starter, a bike chain) from programming, so
  those questions are no longer sent to a coding model; questions about
  developer tools like git count as code.
- The truth matrix's Devices section says when the app has not yet checked
  your other devices since it started, instead of showing the time from
  before the restart.
- The truth matrix gives each model three minutes in the answer-quality
  step (a slower one is reported as too slow here, not failed) and shows
  a line when a question runs long; the keep-awake helper ends with the
  app however the app ends.
- When the system asks Your Own AI to quit (a logout, a closed terminal),
  it says so in its log and shuts down cleanly, stopping its model
  servers. Freeing the chat model's port only ever stops the server
  listening there, never the app itself.
- Re-indexing your document library (after the memory model changes) no
  longer holds up questions: it sends four passages at a time, so a
  question's own lookup waits a moment, not half a minute.
- On a Mac, the helper model starts when there is room by the same memory
  figure the model loader uses; it was refused with plenty free.
- The truth matrix has a Devices section: the Vault, when this device
  last backed up its AIs and everything else, how old this Vault's copies
  of your other devices are, the last check for their changes, and where
  this device is listed for them. It also asks the loaded model for one
  named tool the way a program does, and says when the agent program
  installed is older than the one this app ships.

## [0.8.1] - 2026-09-30

### Fixed
- **Mac: identities switch for every username.** The key store's socket
  moves to a short runtime path when the profile folder is too long for
  macOS, which a longer username alone could cause. Before, such a Mac
  quietly stayed on one shared folder and could not switch identities.
- **The restart into another identity comes to the front.** After
  Restart on the identity switch notice, the new window appeared behind
  the Vault; it now shows and takes focus at launch and again when the
  network is ready.
- **Windows: no more flashing terminal windows.** Every model load and
  the tool installers (Git, Blender, the shell steps) opened a console
  window for a moment. Those helpers now run without one; the engine and
  the identity sidecars already did.
- **The identity switch notice stays until you restart.** Clicking beside
  the card closed it for the session while online models and backups stayed
  paused. Later now leaves a strip at the bottom of the window with the
  Restart button until the app restarts.

## [0.8.0] - 2026-09-25

### Highlights

- **Your notes, in your AI.** New Obsidian and Logseq tools: your AI
  searches and reads your notes and, when you allow it, writes them. One
  switch also keeps those notes among the AI's documents, so it remembers
  them in every chat. See *Tools*.
- **Documents that keep up.** Keep any folder in sync: new files are
  read, edited ones read again, deleted ones leave. A document that moves
  is found again by its words, and one whose file is gone keeps answering
  with Check again, Relink and Remove on its row. Sources under a reply
  shows exactly which passages the AI was given. See *Your documents*.
- **Talk while it works.** Press Enter while your AI is still answering:
  it finishes its sentence and your message goes next. In a project,
  your message reaches the agent at its next step without stopping the
  work. See *Everyday comfort*.
- **Projects you can watch.** Every step is named after what it is, with
  its own glyph; background tasks keep their own row with a Stop button;
  when Auto will not take a step on its own, the question comes as a card
  above the input field. Sessions start faster and say how far they are
  through reading the project. See *Projects*.
- **Tools that feel like chat.** An AI with a tool uses it only when a
  message calls for it. A tools turn looks like chat: one grey line above
  the reply opens to the steps, and the page moves the moment you press
  Enter. See *Tools* and *Projects*.
- **Your own server is your own hardware.** A computer you run yourself
  counts as your offline models in both Auto modes, takes a question when
  it holds the stronger model, and can run project work. If it stops
  answering, work carries on here. See *Models*.
- **Search inside your conversations.** The Memory page finds words
  inside every conversation, not only titles, and opens on the message it
  found. The words are kept encrypted on this computer. See *Records*.
- **Runs better on the machine you have.** Graphics memory read from the
  driver on NVIDIA cards, the small helper models on the card when there
  is room, less memory used on small computers, offline models on older
  Macs, and one plain card when a computer cannot run a model, with the
  way forward. See *Models*.

### Tools

- Your Own AI Build 0.4.0. The agent behind projects and tools is
  rebuilt on the latest upstream: sessions open faster because model and
  tool connections start in the background, the first reply comes sooner,
  background commands report as live tasks with streaming output, helpers
  (subagents) carry their own label and can be messaged, tool results
  from MCP servers arrive as structured data, and waits on long tasks
  allow up to an hour instead of ten minutes. Nothing about what the
  agent sends anywhere changed: it still talks only to this app's local
  server.
- "Add your own" asks for a few things you would say to use the tool
  (optional, one per line), so a chat message that sounds like one reaches
  it and small talk does not; a tool without them is judged by its
  description, which sends more messages to a session than needed.
- One Set up list per tool. Each tool card now opens a single list of
  everything that tool needs, in order: Your Own AI Build (the free add-on
  that lets your AIs use tools), the programs the tool runs on, the tool
  itself, its settings, which AI uses it, and any check the tool declares
  (for Blender, its add-on). Each line shows where it stands and has its
  own button - nothing downloads or installs until you press that line's
  button - and the list ends on Ready, or on exactly what is still
  missing. It also says when a tool is switched off in chat for the AI
  that has it. The Tools page says so when Your Own AI Build is not
  installed, and the tools chip in chat opens the tool's list directly.
- The Tools page is laid out like the offline models page. Your Tools
  comes first, as compact rows that each say in one line whether the tool
  is ready or what it is waiting on; Available Tools follows, and a card
  there has one button: Add. Adding downloads nothing - it puts the tool
  in Your Tools and opens its Set up list, where the tool's own download
  is a line with its own button like everything else. Tools you
  added yourself get the same Set up list, which replaces the separate
  settings window and the "Used by" list.
- A question about the world right now - the latest news, today's
  weather, a price at this moment - goes to web search even when the AI
  carries a notes tool, instead of being looked up in your notes. It stays
  with the tool when it is about your own things ("what did I add to my
  notes today?"), names the tool, or the conversation is already using it.
- Tools only when a message needs them. An AI that carries a tool used to
  answer every message through a tools session - slower to start, and more
  paid tokens on an online model - even for "thanks". Now a message goes
  to a session when it names the tool, sounds like what the tool does, or
  the conversation has already used a tool; anything else is an ordinary
  answer. The check runs on this computer, with no model call. When it
  gets it wrong, the reply has "Answer again with tools". Without the
  small helper download nothing changes: every message still goes to a
  session.
- A tool's settings are harder to leave unsaved: Save is a real button, an
  amber "Not saved yet" shows while what you typed differs from what is
  stored, and the last line of the Set up list says to press it. Settings
  that do not apply (a Logseq graph folder while "database graph" is on)
  are greyed out.
- Logseq. A new tool card: your AI searches your Logseq graph, reads pages
  and blocks, follows backlinks, runs queries, and - when you allow it -
  creates and edits pages and blocks. It works with both kinds of graph,
  files and the newer database, through Logseq's own HTTP API on this
  computer, so Logseq has to be open with that server started; the card's
  Set up list checks for it and says how. An API token is required. It
  starts read only; one switch allows writing. For a graph kept as files,
  a second switch also reads the folder into the documents of each AI
  that uses the tool and keeps it in sync. Needs uv; the first session
  fetches the tool itself (about 45 MB).
- Obsidian. A new tool card: your AI searches your Obsidian vault, reads notes,
  lists folders and tags, and - when you allow it - writes and edits
  notes. It works on that folder directly, so there is no Obsidian plugin to
  install and Obsidian does not need to be open. It starts read only; one
  switch in its settings allows writing. A second switch, on by default,
  also reads those notes into the documents of each AI that uses the tool
  and keeps them in sync, so the AI remembers your notes in every chat, not
  only while a tool is running. Needs Node.js 20 or newer; the first
  session fetches the tool itself (a few MB).
- An AI that carries a tool remembers its documents. A chat that runs
  through a tools session, and a project session, are now given the
  passages of the AI's own documents that match the question, the same
  ones an ordinary chat gets. Before, an AI with a tool switched on never
  saw its documents at all.
- Your first message waits for the tools. A chat that carries tools opens
  once every tool has finished starting ("Getting your tools ready..."),
  so the AI no longer answers a first message without them. A tool that
  never starts cannot hold the chat up: after 45 seconds it opens anyway
  and says which tool did not start.
- Change a tool's settings and the next message uses them: the chat opens
  a fresh tools session instead of carrying on with tools set up the old
  way.
- A tool that cannot join a session says so on the turn, with the reason
  (a setting not filled in, an address that is not on your computer or
  network), instead of being left out without a word.
- A tool's settings can now be switches and folders (with a folder
  picker), not only text.
- The "this computer or your own network only" rule for a tool's address
  is checked again on the address as it is used, once its settings are
  filled in.

### Your documents

- Sources shows the AI's own documents. When a reply was given passages
  from documents you have given that AI, the Sources button under the
  reply lists them - which documents, how many passages, and the passages
  themselves as the AI saw them. It works in an ordinary chat and when the
  AI is using a tool or working in a project. These are the passages the
  AI was given, not proof it used them; Verify sources still ties a claim
  to a quote. The list is kept in your records (names and counts), in the
  transcript export and on the Records page.
- Sources come back when you reopen a conversation. Web links and quoted
  sources were always recorded, but a reopened conversation had no Sources
  button. It has one now.
- Only passages that fit the question are given to your AI. A question
  that matched one document used to arrive padded with passages from
  unrelated ones, because every slot was filled. Now a passage has to score
  close to the best match, and when nothing in your documents fits the
  question, no passages are given at all - your AI still knows which
  documents it has. Less for the model to read, nothing irrelevant to be
  led by, and no private text sent to an online model for a question it
  has nothing to do with.
- Follow-up questions find the right document. A short message that
  leans on the conversation ("and the updated figure?") is matched to your
  documents together with the question before it, not only on its own
  words.
- A document that went offline and turns up in a synced folder - moved or
  renamed into it - is recognized by its words and pointed at the file.
  Its card, who can read it and its history stay; it is never added a
  second time beside itself.
- The library does one job at a time. Adding documents, a folder check, a
  search for missing files and finding files after a restore no longer run
  over each other; a second one asked for while one runs says which job
  has the library. Each running job has its own Stop: a folder check and a
  search now have one where they run.
- Choose several documents at once. Both document lists have a tick box
  on each row and a Select all, with one Remove for the chosen ones after
  a confirmation.
- One document, once. When a document's file went missing and its words
  turn out to be in the library already under a newer record (a synced
  folder took the moved file in before the old record knew), the two are
  merged: the older record, with its card and history, takes the file.
  And Read again on a document whose file is gone no longer forgets the
  document's fingerprint, which is what finds the file later.
- A document whose file went missing has a Check again on its row: one
  press looks where the file was; back with the same words, the row clears
  with nothing read; still gone, it says so. Relink is for a file that is
  somewhere else now.
- Inside a synced folder the folder decides: a file deleted there takes its
  document with it, whichever way the document first arrived (a note
  deleted in Obsidian used to sit "still waiting for its file" on every
  check). Outside a synced folder nothing is ever removed for you - a
  missing file only goes offline, with Check again, Relink and Remove on
  its row. The automatic look says what it changed, in the same words as
  Check now.
- The documents list looks for moved and edited files when you open it,
  the same look that runs when the app comes back to the front, at most
  once every ten minutes.
- Search for them. When several documents need their files, one press
  looks through your home folder and the usual places on this computer.
  A file counts only when its words match, never by name alone. An
  external or network drive is searched only when you choose it.
- Folders kept in sync ride your Vault backup, by their place (Documents,
  Downloads, the desktop) and path, so a restore on this or another
  computer keeps them in sync again where that place exists.
- Adding documents without the small helper download now says so where
  you add them, with the download right there, even if you dismissed the
  offer on the home page. That offer is also shorter and says plainly what
  it is for: remembering what you tell your AIs, and reading documents.
- Keep a folder in sync. Drop a folder on an AI's documents, or press
  Keep a folder in sync - your Logseq or Obsidian notes, or any folder of
  documents - and it stays current: new files are
  read, edited ones are read again (the document keeps its card and who
  can read it), deleted ones leave. Checked a few minutes after you open
  the app, every half hour, and when you press Check now. A folder that
  cannot be read (a drive that is away) changes nothing. Logseq's own
  backup copies are left out.
- Files kept in a cloud drive are left alone. When OneDrive, iCloud or
  Dropbox keeps a file online only, the app sees the name and never
  opens it (opening would download it), never takes it for deleted, and
  says how many it skipped. This matters even if you never chose a cloud
  folder: with OneDrive's folder backup or iCloud's Desktop & Documents,
  your own Documents folder is one.
- A document you added yourself is never removed without you. If its
  file goes missing it is kept, goes on answering from what was read, and
  is marked as having no file. Inside a folder you keep in sync, only the
  notes the folder itself found leave when you delete them.
- Documents stay linked to their files. A document you give an AI keeps
  track of its file: when the file changes it is read again (the row
  says when), and when the file cannot be found the row says so and
  offers Relink and Remove - the document goes on answering from what was
  read. If a whole folder moved (three or more documents from one place),
  one Locate finds them all again; with three or more documents needing
  files you can also find them in a folder or remove them together. A relinked file with the same words is
  only moved, not read again. Each row can also be read again by hand.
  Checked a few minutes after launch, every half hour, and when you come
  back to the app. Files dropped on the chat input are one-message
  attachments and are not tracked.
- Documents that came back from a backup without their text use the same
  Relink, Locate and Remove - the separate notice is gone.
- The documents list follows every change: a drop, an import started
  elsewhere in the app, or a folder check in the background.
- A very short document shows its own words on its card. A model asked
  to describe a one-line note used to make something up.
- Notes read as notes. A Markdown page from a notes app is taken in by
  thought, not by length: each top-level bullet stays together with its
  sub-points, a title and tags are kept as words while ids and other
  bookkeeping are dropped, `[[links]]` read as plain words, and a long
  passage is never cut in the middle of a word. Applies to documents read
  from now on.

### Projects

- Every step in the rail is named after what it is. A wait says what it
  waits for ("Waiting for generate-articles.sh"), a stop names the task
  it stopped, a helper is "Started a helper: <its task>", a web search
  carries its query and a web page its address, a tool from Obsidian or
  Logseq says so, a skill names itself, and a command the AI described is
  labelled by that description. "Waiting for a background task" is gone:
  the label is decided by a table keyed by the tool's own name, with the
  agent's title as the last fallback, and a later update can only replace
  a label with one at least as specific. Finished steps read in the past
  tense ("Read package.json"). A build check holds the table to events
  captured from real sessions, so this cannot quietly regress.
- The rail tells the story, in two views. Every agent turn, running or
  reopened, shows the AI's words and between them the steps it took, in
  the order they happened; a finished turn no longer folds behind a
  "Steps" button. A Simple | Detailed control sits in the rail header:
  Simple folds steps of a kind into one row ("Read 4 files and searched
  twice", "Ran 3 commands"), folds a wait into the step it waits for and
  keeps thoughts out of the way; Detailed shows every row, thought and
  live line as it arrives. The choice is per surface, projects Detailed
  and chat with tools Simple by default, changeable on any rail, in
  Settings, or with Ctrl+O. The brain icon is gone. Esc stops a running
  turn.
- Thoughts are rows. "Thought for 12 s" with a brain glyph, opening to
  the text, instead of italic paragraphs between steps.
- The header of a finished turn sums it up: "Read 4 files, ran 3
  commands, edited 2 files · 6 m 20 s · 4.7k tokens", with a "2 files
  changed +52 -9" chip that opens every diff. While it runs the header
  says who is working where, and the line under the rail says what is
  happening now, how long, and how much.
- A background task that outlives the turn stays as its own row, "still
  running", with its latest line and its clock, until it ends; the last
  line it printed is kept in the record, so a reopened turn still says
  it. The agent's own word on background tasks (0.4.0) ends such rows
  properly, red with the exit code when they fail.
- The plan shrinks to the current item with a "3 of 7" count; click for
  the rest. A command row copies its command; a file row opens the file;
  a failed row offers Try again. A helper's steps nest under its row.
- Your tools carry their marks. Obsidian, Logseq and Blender show their
  own logos, monochrome like every other glyph, on the Tools page, on the
  rail, on permission cards and in the activity tray; the activity tray's
  rows use the same glyphs as the rail.
- A desktop notification when a project turn that ran longer than half a
  minute ends while you are in another window: the AI's name and what it
  did, never the reply. Off in Settings.
- Rail steps have a face. Each row carries one grey glyph for what it
  is (a file, a folder, a search, a pencil, a terminal, the web, a
  helper, an hourglass, a plug for a tool, a sparkle for a skill) in a
  small box, the label in the app's own font, and its time once it has
  run past ten seconds. Color means status only: a soft ring breathes
  around a running step, and a failed one turns red, says how long it
  ran, and opens itself with the error text. The permission cards use
  the same glyphs.
- The record of a turn keeps more of the truth: each step's tool name,
  server, start and end times, the last line a background task printed,
  and why a failed step failed. The size ladder now keeps the AI's spoken
  words when a very long turn has to be trimmed; only the steps in the
  middle go.
- When a tools session warns that the model's window is small, it now says
  why: a context pinned in Fine-tune is named as the cause, with where to
  change it; a machine that cannot afford more gets the other advice
  (a bigger-window model, or fewer tools on the AI).
- A project session's context window is the window of the model that
  serves its agent turns, sized the way the loader sizes it, and a model
  switch for an agent turn loads with at least that window when the
  machine holds it. The log shows the window the session was told and
  the window the server has. A turn that ends on an error no longer
  shows its last command as still running.
- Auto permissions ask. A step Auto would not run on its own used to be
  refused with "the system blocked" and the AI asking in text; it now
  comes to you as a card. The card sits above the input field while it
  waits, so there is no scrolling or clicking to find it, and the rail
  keeps the decision as a one-line receipt. Build 0.4.1.
- Faster to the first step. The coding model loads in the background the
  moment a project opens, five tools the AI never used no longer ride
  every call, the embedding model warms before your first question, and
  the field clears the instant you send. While the model reads the
  project in, the rail says "Taking in the project so far · 60%".
- Condensing only when it must. A session was being told a window a
  quarter of the size its model actually ran at, so it condensed its
  notes after every step; every local session now gets a 32k window and
  learns the served size from the engine itself.
- Helpers on the rail. A helper's own steps nest under its row, its
  progress shows as the row's line, a wait on it reads "Waiting for the
  helper", and its text never lands in the AI's reply. A command the AI
  runs in the background takes its task from the agent's own word, keeps
  running on its row until the agent ends it, and a wait on it is named
  after it. A running task or helper has a Stop button; a stopped task
  reads "Stopped", not failed. A command that exits with an error is a
  red step with its last lines and the exit code as the reason.
- Detailed opens every step by itself and the rail follows its newest
  row, so the jump pill reaches it; a chain of tiny thoughts reads as one
  row; the folder chip says what the project is doing (starting, running,
  waiting for you, done); switching AI with a project open reopens the
  session for the new AI; pasted text keeps its line breaks in the field
  and in your bubble; skills carry their own icon from an `icon:` line
  in their SKILL.md, and a hand-added tool can fetch its site's icon on
  request. An offline-only AI whose coding model is a small one gets one
  line on the turn saying so, with the online door under it.
- Project work runs on your server when you say so: Settings › Routing
  has "Project work runs on" (Auto, this computer, your server). With
  your server chosen, the session is told the server's window, and a
  server whose window is smaller than the session's keeps project work
  here and says why.
- Chat with tools has its own shape. No box and no Simple or Detailed:
  while it runs, each action is its own collapsed row with its glyph and
  name; once it is done, one grey line such as "Read 2 files, ran 1
  command" that opens to the rows; the AI's words are plain chat text.
  The Simple and Detailed control, the setting and Ctrl+O belong to
  projects only.
- The page changes on the keystroke. For an AI that carries tools, your
  message and a "Thinking.." line go up before the app decides whether
  the message needs a tool and before the session opens; the line then
  says "Getting your tools ready.." and "Looking through documents.." as
  it goes. On a small card an offline send used to sit on the empty
  view for fifteen seconds first.
- Quality first for agent work. Project and tools sessions now pick the
  most capable model that runs on this computer, by capability, then
  size, then fit, and a weaker model already loaded gives way, one reload
  per session. A fully-on-card 2B used to beat a partly-offloaded 4B of
  the same grade, and the 2B could not drive the Obsidian tool.
- When a small model struggles, the turn says so in plain words: two or
  more steps that ended red, or a tools turn that never got a tool call
  to work, on an AI kept offline, once per session. Without a plan it
  reads "Your AI found this hard. Tasks like this need more than the
  models this computer can run. Online models do them in one go. They
  are an optional paid service, and everything offline stays free.",
  with a link to the Online Models page; with a plan, one button sets the
  AI to Auto - Online and Offline and sends the message again; and an AI
  pinned to a smaller model is told which model on this computer does
  better, with no door. Never on our own faults, and never when Online
  and Offline was already on.
- A tools session is told where a tool's things live: the folder it runs
  in is empty scratch space, notes and scenes exist only inside the tool,
  and their paths are the tool's own, as listed. Passages from the AI's
  documents that came from a synced vault say they are library copies.

### Models

- A server you run yourself (Settings › Engines) is part of your offline
  models. The old "Auto - My Hardware" choice is gone: on Offline Only
  and on Online and Offline alike, the server takes a job when it holds
  the clearly stronger model for it, and stays out of it otherwise. An AI
  still set to the old choice behaves as Offline Only. The card shows the
  server's window, its speed and its models, and says plainly that
  Fine-tune does not reach a server: its window and threads are set on
  that computer. A turn served by the server says so on the turn, and a
  server that stops answering, on connect or halfway through a reply, is
  set aside for a minute and picked up again on its own.
- Every model load shows in the header chip and the action bar,
  whichever path started it: a project turn's switch, the session's own
  pre-load, the vision sidecar.
- A helper on the processor gives its memory back when the computer runs
  short. A helper checked for room only when it started; if the rest of
  the machine grew afterwards, it kept its memory while the system swapped
  (the chat model's own weights were paged out and read back on every
  reply). The app now reads free memory every ten seconds, and on Linux
  the kernel's pressure figure too, and under sustained pressure stops an
  idle helper model, says so in the activity tray, and starts it again on
  demand once there is room.
- Two requests no longer trip over each other on a local model. Each
  local server takes one request at a time - the reply included - so a
  request always has the whole context window; two together used to fail
  with "context size exceeded" when their sizes added up past it (an AI's
  two parallel calls in a project session; three memory extractions at
  once on the small helper).
- Several graphics cards: a model now runs on the biggest card alone when
  it fits there (pooling is always slower - a token passes through every
  card in turn) and is pooled across all cards only when it does not fit.
  Fine-tune gains a "Graphics cards" row on such computers: Auto, Biggest
  card only, or Pool all cards (more memory and a larger context, slower),
  and its bench measures the pooled case so the row shows real numbers.
  Model sizes are graded against the biggest card, not a pooled total.
- A computer whose only graphics is integrated now gets a measured choice:
  Fine-tune's bench tries the processor against the integrated graphics and
  keeps the processor when it reads and writes at least 10% faster (an
  Intel UHD 630 read at 29 tokens a second and wrote at 5.6; the same
  machine's processor did 52 and 9.1). A modern integrated GPU that wins
  keeps the model.
- On the bundled graphics engine with a graphics card, the bench also tries
  bigger batches and keeps them per model where they read faster.
- Long prompts read faster on a split model. Fine-tune's bench now tries a
  bigger batch for a mixture-of-experts model whose expert layers sit in
  main memory, and keeps it where it read at least 15% faster (measured on
  a 4 GB card: an 8,000-token prompt 501 to 699 tokens a second, for about
  200 MB of graphics memory). A model that fits on the card whole gains
  nothing from it and is left alone.
- A computer with several different graphics cards is described truthfully:
  each card by name with its size, biggest first (a box with an RTX PRO
  6000, an RTX 4090 and an RTX 5060 Ti read "2× RTX 5060 Ti (128.9GB)").
  The figure models are sized against is the biggest card's, not a pooled
  sum: a model runs on one card, and that is what the welcome pick and the
  system line now say.
- On a small computer the first reply no longer takes twice as long. After
  a model loads, the app reads the AI's instructions once so the first
  question only pays for its own words; a question sent during that read
  used to be processed side by side with it on the same few cores, both
  slow, one thrown away (a 2-core Mac: three minutes to the first word).
  Now the question waits for the read to finish and starts from it.
- Background work that rides the chat model when the small helper is not
  installed - remembering what you said - now waits until your reply has
  finished instead of competing with it.
- The small helper model takes 1.3 GB less memory when it runs on the
  processor, at the same speed. The processor engine keeps a faster,
  repacked copy of a model; the app also kept the original mapped from the
  file, never read again. It is now read straight into memory (measured:
  4.0 GB down to 2.7 GB, 35 tokens a second either way). On a 16 GB computer
  the old figure pushed other programs out to the swap file, felt as short
  freezes.
- Models whose weights stay in main memory - a model running on the
  processor, a large mixture-of-experts model split between the graphics
  card and main memory, and every model on a Mac - are read straight into
  memory too. Measured: a 4B model on the processor 4.8 GB down to 3.3 GB
  at the same speed, ready in 6 seconds instead of 14; a split 8B model
  reads prompts 67% faster. A model that fits on the graphics card whole is
  loaded as before.
- What a helper holds on the processor is now measured after it starts, the
  way a graphics-card placement always was, and the app checks that figure
  against free memory before starting one: with too little room the helper
  waits instead of squeezing everything else. The same measurement is
  taken for a chat model whose weights are in main memory, so the fit
  figures come from what the machine holds: on a computer without a
  graphics card the grade uses that measured figure, a split model's main
  memory side does too, and the free memory credited back for the loaded
  model can no longer read past the machine's total (a Mac reported
  "free 18.6 of 16.0 GB").
- "Fine-tune" now means one thing: how a model runs on this computer -
  speed, context, memory. The sliders for how replies are written
  (creativity, word variety, rare-word floor, repetition brake) moved out
  of "Fine-tune this computer" into their own section in Settings, "Reply
  style for every AI", and the same sliders in an AI's form are now
  "Reply style for this AI". Nothing you had set changes.
- The Offline Models page grades its rows and picks again once a
  downloaded model has finished loading, so a new download's row and its
  card on Best for this computer are right without a page refresh. The
  log records the figures each grading pass read.
- Fine-tune measures the context the model runs at, so the status line
  shows Automatic's speed as soon as the measurement finishes. The run
  reads the card's free memory fresh after the chat model has left it,
  and the slider opens on the stop nearest the current setup. When the
  exact setup was not timed, the line names the nearest measured stop.
- New online models, with no app update needed for the catalog: GPT-6 Sol
  and GPT-6 Luna (OpenAI, at half the GPT-5.6 rates) and Grok 4.7 (xAI, at
  the same rates as 4.6). GPT-6 Luna now takes Everyday questions and
  Grok 4.7 (Web) takes questions that need current information; GPT-6
  Astra keeps the hard questions, agent work and planning. Grok 4.6 leaves
  the catalog, and GPT-5.6 Sol is billed at OpenAI's new lower rate. The
  Online Models page marks the Auto picks from the catalog itself, so a
  slot that moves shows on the right card at once.
- Two writing models join the offline catalog, both for computers with
  32 GB of memory. **Hemmingway 1** (Altworld, built on Qwen 3.8) writes
  the everyday things - messages, emails, the note you keep rewriting -
  and gives you the text rather than a memo. It is free for personal use
  and not for business use, and the app says so before the download.
  **Skyfall 31B** (TheDrummer, built on Mistral's Magistral Small) is a
  creative-writing and roleplay model with no content filtering.
- On an NVIDIA card, free graphics memory is read from the driver's own
  count, which sees every process on Windows as well as Linux. The
  models page, the loader, the fine-tune run and project sessions all
  size from that one figure, and every healthy load records what it
  really took on the card, so grades and "runs at" match what loads.
- The memory model and the helper model use the graphics card when there
  is room. After a chat model loads, the app reads the card's free memory,
  keeps a margin for the chat model, and starts each helper on the card
  when its measured footprint fits, or on the processor when it does not.
  Before a model switch the helpers give the card back, and the decision
  is taken again once the new model is ready. A helper that fails to
  come up on the card runs on the processor and the machine remembers
  that. Settings › Engines has one choice, Automatic or Keep on the
  processor. The log says where each helper runs.
- A model's own end-of-turn marker, read from its chat template, joins
  the stop list for every local request, the memory portrait and
  document cards included, so a marker the engine does not treat as an
  end token no longer appears as text. One already in stored text is
  trimmed on display.
- Offline models run on older Macs. The Mac AI engine was built for the
  newest macOS only, so on an older macOS it never started and a model
  would not load. The Intel engine is now built for macOS 12 and later,
  and no longer uses a part of macOS that older releases lack, which
  made it stop on its first answer there. On Apple Silicon the engine is
  supported from macOS 13.3: on an older macOS the app says so on the
  start view and above the Offline Models list, before anything is
  downloaded. Where an operating system cannot run the engine at all,
  the app says that too, and a load reports it instead of "too slow" or
  "crashed". If the engine stops part way through an answer, the chat
  says so in plain words. The engine line in a report names what the
  bundled engine runs on: Metal, Vulkan, or the processor on Intel Macs.
- When this computer cannot run a model - too large for it, too slow to
  load, a graphics card the engine cannot use - the chat now shows one
  card that says so, offers the Offline Models page for a smaller model,
  and adds a single line that online models run at full speed on any
  computer and are an optional paid service. Someone with a plan is told
  how to use it instead. The line never appears on a fault of ours.
- The app responds on macOS 12 and earlier. On those Macs the window is
  drawn by the system's own, older browser engine, and one line of the
  app's code was written in a form it could not read, so buttons, the
  Settings menu item, the chat box and the diagnostics report did
  nothing while plain links still worked. The line is rewritten, the app
  is now built for that older engine, and every build is checked against
  it.
- The MLX engine preview is offered only on macOS 14 and later, the
  oldest release it can start on. On an older macOS it was offered,
  downloaded, and then could not run.

### Your Flowsta identities

- Each Flowsta identity has its own set of AIs, conversations and memory.
  The first start of this version moves what is already here into the
  folder of the identity in your Vault; after that, Your Own AI opens
  whichever identity your Vault holds when it starts. With one identity,
  nothing changes.
- If your Flowsta Vault changes to another identity while Your Own AI is
  open, the app stops acting for the one it opened with at once: online
  models pause (a reply already running is ended, so nothing more is
  billed to that identity) and Vault backups wait. A card offers to
  restart into the identity the Vault holds now. Nothing is signed out
  or lost - switch back and restart to return.
- On a computer with several user accounts, Your Own AI talks only to the
  Flowsta Vault running in your own account. Another account's Vault (or
  a second Vault build) on the same computer used to answer first, so a
  sign-in could wait on a Vault whose window you could not see.

### Records
- Search inside your conversations. The Memory page's filter box now finds
  words inside every conversation of that AI, your own and imported, not
  only titles: the best match per conversation with the matching stretch
  marked, opening on the message it found. The first search reads the
  conversations for search once (a progress line says how far, and it can
  be stopped); every message after that joins as it is recorded. The words
  are kept in an encrypted cache on this computer, never in the clear.
- Your records are read a page at a time. A long list of conversations,
  or one very long conversation, no longer has to arrive in a single
  read: the drawer, opening a conversation, backup to your Vault, restore
  and import all read in pages, and a list that stops part way keeps
  what it already has. A backup still takes a conversation whole or not
  at all.
- A conversation opened from the drawer stays open: the chat is cleared
  before the records are read, never after them, so the first open after
  launch shows its messages like every later one.

### Everyday comfort

- The activity card's download row keeps its text current: the percent
  and "x of y" move with the bar. Writing a document's card shows its
  progress through the parts of a long document.
- Say something while your AI is still answering. Type and press Enter
  during a reply: the reply finishes its sentence and stops, your message
  goes next, and the AI carries on from what it had already said. Nothing
  to choose. Stop still stops at once.
- In a project, say something while the agent is working and it reaches
  the agent at its next step, without cancelling the work in progress.
  Your message shows in the conversation where you sent it and the work
  carries on below it.
- A reply you stop is kept as far as it got, marked as stopped, and is
  recorded that way. A reply stopped before its first word leaves nothing
  behind.
- Stop on an online model's reply now ends it at the provider too, so a
  stopped reply is metered for what you received, as an estimate.

### Smaller fixes

- A bigger micro-batch the bench kept counts its own card memory (about
  200 MB) in a model's estimate.
- The truth-matrix report says what its speed figures measure: writing at
  a near-empty context, and reading a short prompt where start-up cost
  dominates; the bench leg reads a long prompt too and labels both.
- The diagnostics report says how much memory is available now, the figure
  models are graded against, instead of a "used" figure that did not add up.
- Without the small memory model installed the log said so once and moved
  on; it used to write two warnings about a "failure" on every routing
  decision, which hid everything else in a diagnostics report.
- The helper models dropdown in Settings now follows the light and dark
  theme like every other dropdown. When the helper models are not
  installed, that spot offers the download instead of a choice with
  nothing to place.
- Back up now while a backup is already running (the launch pass or a
  Vault unlock fires one first) now says so and clears itself when that
  backup finishes, instead of reporting "did not complete" and leaving the
  note on screen after the backup succeeded.
- "Search for them" on missing documents writes one log line with what it
  found, what is still missing and what could not be read.
- Manage plan and Sign out on the Flowsta account panel sit on their own
  lines.
- Fine-tune's measured slider no longer pins the context when it lands on
  the "auto" stop. The automatics already take the measured winners at
  that size, so sliding back to auto returns to Automatic and Save clears
  the entry, instead of leaving a pinned context the person did not mean
  to set.
- Opening a conversation from the drawer is written to the app log end to
  end: which AI it matched and how, what the records answered (entries,
  records read, anything skipped, the time taken), and what the page
  did with it. An empty answer says which of its causes it was. The
  diagnostics report carries these lines.

## [0.7.2] - 2026-09-09

### Highlights

- **Every real book reads in.** EPUB and HTML files with accented letters,
  curly quotes or dashes read in, a page of dense mathematics no longer
  fails a document, and the progress line counts the pieces inside the
  book being remembered. See *Your documents*.
- **One activity card for everything in the background.** Downloads, the
  documents being read for an AI with a Stop, the cards written after,
  and the first model's ready note, in one card on every page. Reading
  keeps going while the app is open, whichever page you are on, and the
  Knowledge tab and memory page follow it. See *Everyday comfort*.
- **Fine-tune, measured first.** The dialog opens on what the model runs
  at now, offers Measure on this computer with its cost stated, then a
  slider from Faster answers to More room that says what each setup means
  in pages in view and words a second. The sliders wait under Set it
  yourself. See *Models*.
- **Deletions hold across your computers.** A conversation deleted on one
  machine stays deleted after a restore on another, and a very large
  conversation the Vault does not hold yet is given the time it needs to
  reach the backup. See *Your records*.
- **Windows shows the real free space** on the drive that holds your
  models, and checks it before a download. See *Models*.

### Your documents
- EPUB and HTML files with accented letters, curly quotes or dashes read
  in. The reader walked those files byte by byte and stopped at the first
  such character, which left the import saying "reading" with no end.
  A file the reader cannot handle now fails on its own and the rest of
  the drop continues.
- A passage the memory model cannot take whole, such as a page of dense
  mathematics, is shortened until it fits, so one such passage no longer
  fails the document.
- The progress line counts pieces inside the document being remembered
  ("Remembering 2 of 6: book.epub (1,240 of 3,500 pieces)"), and the log
  records pieces and seconds per document.

### Models
- On Windows, Settings shows the real free space on the drive that holds
  your models, and the free-space check before a download runs there
  too. The models folder's path is now matched to its drive the way
  Windows names it.
- Fine-tune is a small button on each model's row. The dialog opens on
  what the model runs at now and where that came from (automatic,
  measured here, or set by you), then Measure on this computer as the
  main event: one sentence that says the cost, one button. After
  measuring, a slider from Faster answers to More room, a card that
  says what each setup means in pages in view and words a second, the
  automatic pick marked on the scale, and one line on the trade-off.
  The sliders live under Set it yourself. Save Changes closes the dialog
  and the outcome shows in the activity card.

### Your AIs
- The edit dialog is headed with the AI's name, following the name field
  as you type.
- The Knowledge tab and the memory page show a read that is already
  running for that AI, wherever it was started, and their rows appear as
  each document lands.

### Your records
- A conversation not yet in your Vault is given the backup's long wait to
  read, so a very large one (a long project session) reaches the backup
  on the first pass instead of waiting forever. One the Vault already
  holds keeps the short wait, since its previous copy is carried.
- A conversation deleted on one of your computers stays deleted after a
  restore on another. Each backup carries what its computer deleted, and
  a restore honors that list along with the one kept here.

### Everyday comfort
- One activity card, bottom right, on every page, for everything running
  in the background: model, engine and Projects helper downloads, the
  documents being read with the pieces inside the current one and a Stop,
  and the cards being written afterwards. Jobs stack as rows, a finished
  row clears itself after a moment, and a failed one stays until dismissed.
  Reading keeps going while the app is open, whichever page you are on,
  and your AIs draw on each document as soon as it is in. A read names
  the AI it is for. The first model's "is ready" note and the vision
  download show there too.

## [0.7.1] - 2026-09-07

### Highlights

- **Your documents, read whole and remembered once.** Everything you give
  your AIs lives in one collection of your own: whole books and folders,
  EPUB included, read on your device with a card written for each. An AI
  answers from every document it has, not the two a search happened to
  reach, and your own writing carries a Mine tag. The Vault backup carries
  the records, and after a restore the files are read back in from where
  they were, with nothing asked. See *Your documents*.
- **llama.cpp v0.4.0 and a compact context cache.** September's engine
  work on NVIDIA cards, a KV cache at half the memory when Tune on this
  computer measures it clean, an expert split taken from your own
  measurements, and a model switch that no longer counts the outgoing
  server's memory against the next one. See *Engine*.
- **Backups that keep up.** A backup waits for a locked Vault instead of
  giving up, runs after launch and daily, reads only what changed, is no
  longer stopped by one AI with a thousand conversations, and checks the
  Vault against what this device believes it stored. Back up now is a
  button. See *Your records*.
- **A restore that keeps your records straight.** Nothing already here is
  copied, nothing you deleted comes back, and a restore waits for your
  records to start rather than failing at once. See *Your records*.
- **Records you can tidy.** Find conversations by title, narrow to the
  app, the API or imports, select many and delete them behind one
  confirmation. A project session is recorded once, as the conversation
  you see. See *Your records*.
- **The memory page shows what your AIs are told about you.** One
  private block, shown on request: the picture written from your facts,
  a second paragraph written from your documents, and exactly where the
  text goes. See *Memory*.
- **A security pass.** The model servers on this computer take a key only
  the app holds, the CUDA engine download is checked against its published
  checksum, archives are read within fixed bounds, and the app's window
  holds no shell permissions. See *Security*.

### Your documents
- Documents you give your AIs now live in one collection of your own, with
  each AI granted the ones it may draw on. Adding a document on an AI's
  Knowledge tab means adding it to your documents and giving that AI access;
  a document given to two AIs is stored and remembered once. The collection is
  built for size: a whole folder of files, ten years of articles, books,
  read one document at a time with progress and a Stop button, stored in a
  form that a chat turn never has to load whole. Your existing documents
  move into it on their own the first time the app runs.
- Books are read whole. The attachment reader's 256 KB cut, right for a
  chat prompt, no longer applies to a document added to your documents.
- Answers draw on more of a document: up to eight passages per question
  with an online model and five with a local one, instead of three, chosen
  by meaning across all of an AI's documents and named by document, and a
  passage no longer loses its place for scoring a little below the best one.
- The reading-room check counts the whole prompt, memory and documents
  included, before a local model answers. Before, a long memory block could
  push the persona off the front of a small window unnoticed.
- Every document gets a short card, written on your device by the helper
  model or the local model you have loaded, never online: what it is, what
  it covers, who it is for. Long documents are read in sampled parts. The
  card shows under the document on the Knowledge tab and the memory page.
- Every answer sees the whole collection. The document block an AI is
  given with a question now opens with a card for each document it has,
  by name, then the passages that match the question, so "what do my
  documents have in common" is answered across all of them, not from the
  two a passage search happened to reach. On a local model the block is
  cut to the room the window really has; the passages ride next to the
  question rather than in the system prompt, where a small model reads
  them best.
- The Knowledge tab and the memory page show a real drop zone: "Drop files
  or folders here", the file types, and a Choose files button inside it.
- "What your AIs are told about you": one block on the memory page, shown
  on request so the facts lead. It holds the short picture written from
  your facts and a second paragraph written from your documents, your own
  writing first and then what you keep. Both are written on this computer,
  stored encrypted with the facts, and given to your AIs the way the facts
  are; the block says so, and says private.
- Each document carries a "Mine" tag for your own writing, on the
  Knowledge tab and the memory page. It is guessed from the file's own
  author field (DOCX, ODT, PDF, EPUB) against your Flowsta name, username
  and the name you have told an AI, and stays yours to flip.
- EPUB books can be added to your documents, read in chapter order.
- The Vault backup carries your documents' records, cards and tags, not
  the passages, so a large collection can never be the reason a backup fails.
  After a restore, the app looks for each file where it was last seen,
  and under this machine's home folder when the old one differs, and
  reads the ones that are there straight back into their records with
  nothing asked. Only files that moved are asked for: the Knowledge tab
  and the memory page say which, and dropping them on the zone again,
  from wherever they live, or choosing them, reads each one back into
  the same record, keeping its card, its Mine tag and every AI's access. Records are capped in the backup at a size that holds
  thousands of documents; over it, the oldest cards are left out first
  and nothing else.

### Engine
- Switching models on a machine where a large model holds most of main
  memory works again. The free-memory check before a load now counts what
  the running server releases on the switch, so a 20 GB model resident in
  RAM no longer refuses the 2 GB model chosen after it.
- Compact context memory. Fine-tune gains a KV cache setting: Standard,
  Compact, or Auto. Compact stores the context at half the memory, so a
  bigger reading room fits, or a model that spilled off the card now fits
  whole. Tune on this computer measures the compact cache beside the
  standard one, and Auto uses it only where that measurement came back
  clean and within a few percent of the standard speed on your machine.
  The fit grades and the offload split count the cache at its real size.
- Tune on this computer now teaches the automatic expert split. When the
  bench finds that fewer expert layers in main memory ran at least five
  percent faster than the automatic pick at that context, Auto uses the
  measured split at the next load. The Fine-tune dialog says what the
  measurements decided, for the cache and for the split, and scrolls on
  a short window.
- llama.cpp v0.4.0 (build b10809) powers every offline model. Upstream's
  September work rides in: faster attention and expert kernels on NVIDIA
  cards (RTX 50-series most, Ada some), better speculative decoding,
  faster prompt reading, on-demand tensor reading, and first support for
  Qwen 3.8 Flash Next. Every file in the catalog was checked to load on
  the new engine before the pin moved.

### Routing
- A greeting with a time word in it ("hi, how are you doing today") stays
  on your device on a computer without the memory model. The word alone
  used to read as a live-web ask there; a real ask ("what's the weather
  today") still goes online.

### Appearance
- Settings, Appearance gains a switch for the "Continue: ..." link under
  the ask box on the home page. On by default; off for a cleaner home
  page, with every conversation still in the drawer.

### Security
- The three model servers on this computer (chat, memory, helper) take a
  key on every request that only the app holds, made fresh each launch.
  A web page open in a browser on the same machine cannot reach them.
- The CUDA engine download comes only from the app's pinned release and is
  checked against its published checksum before it is installed.
- Documents and skills read from archives (Word, OpenDocument, EPUB, skill
  zips) are read within fixed bounds, and a folder dropped on the Knowledge tab
  is walked without following links.
- The app's window holds no shell permissions; everything that runs a
  program runs from the app's own code with the command shown first.
- The paragraph written from your documents is kept in the encrypted memory store
  with the facts, not in the window's local storage.
- Dependencies: h2 0.4.19; build tooling refreshed.

### Your AIs
- An AI's description keeps itself current. It is now a small template
  filled from the AI's live settings wherever it is shown: {name},
  {personality} ("quirky", "caregiver"), {models} (the model setting in
  words, "the best model for each question, online or on this computer"),
  and optional sentences for a report or code default and for carried tools
  and skills. The default reads "Veebo is an AI with a quirky personality.
  Answers come from models on this computer." Edit the words around the braces and your
  edit stays; Reset to default is one click; a description written from
  scratch is shown as written. The old generated sentence, which went stale
  the moment a personality changed, becomes the live template.
  Small Insert buttons above the box drop a placeholder at the cursor, and
  the six starting AIs from the welcome carry the template with their own
  line of character ("Veebo is an AI with a quirky personality - playful,
  curious and a little unpredictable...").
- The Knowledge tab of the edit-AI dialog offers the memory component in
  place when it is missing, in one line about what it does, with the
  download right there. Before, adding a document failed with a note about
  a "knowledge model" and a Settings page. Knowledge needs the component
  because a document is split into pieces and each piece is remembered by
  meaning, so the AI can pull the right one into a later conversation; a
  chat attachment needs none of that.
- Documents can be dropped onto the Knowledge tab and onto the memory
  page's Documents section, and only that section receives the drop (the
  chat input behind a dialog no longer picks the file up too).
- The tab's buttons use the app's own styling, and a file that cannot be
  read says why in plain words.

### Memory
- "How your AIs see you" is written on your device only: by the helper
  model, or by a local model already loaded. With neither available the
  rewrite waits for one, rather than using the online model that took the
  turn.

### Your records
- A backup that finds your Vault locked now waits for the unlock and
  runs then, instead of being dropped. The app also backs up a few
  minutes after launch when the Vault is open, and once a day while it
  runs if no backup has succeeded in the last twenty-four hours. Before,
  a person who chatted with the Vault closed could go weeks without a
  backup and nothing tried again.
- A backup no longer fails because one AI has more conversations than a
  single read returns in a minute. The backup's read of a cell may take
  up to ten minutes, and an AI whose cell still does not answer keeps its
  conversations listed from the previous backup while every other AI
  backs up. Before, one large AI silently stopped all backups.
- A backup reads only what changed. The app already notes when each
  conversation was last continued; the backup now keeps that stamp with
  each conversation it has stored, and a conversation whose stamp has not
  moved is listed without being read again. The first backup after this
  update reads everything once; after that a backup of many conversations
  takes minutes rather than an hour. The log reports progress inside a
  large AI every hundred conversations.
- One backup runs at a time: a trigger that arrives while a pass is
  running yields to it. An AI whose conversations stop answering three
  times in a row is set aside for that pass, with what it had in the
  previous backup kept listed, so one slow AI never stretches a backup
  into hours. The log names each AI as it is read, with the count and
  the seconds it took.
- Restoring from the Vault no longer fails on an AI with a large number of
  conversations. The check for conversations already on this device uses
  the list the app keeps, and reads a cell live only when that list is
  stale, with the same generous wait as a backup.
- Settings, Backups gains a Back up now button that says what it did,
  beside Restore conversations from Vault.
- A backup checks the Vault against what this device believes it has
  stored there. When the Vault holds fewer conversation objects than the
  device uploaded, each one is checked and the missing ones are read and
  stored again on that pass. Before, a conversation the Vault had lost
  stayed listed as unchanged in every backup and was found missing only
  by a restore.
- A restore no longer brings back a copy of a conversation this device
  already holds, and no longer brings back one this device deleted. The
  already-here check now also reads the backup's own record of what was
  uploaded, a list the app keeps for an AI stays marked for a live read
  until a complete one happens (an ordinary write used to clear the mark
  and hide imported conversations from the check), and each deletion is
  noted so a later restore leaves it deleted. The restore summary says
  how many conversations stayed deleted.
- Restore waits up to two minutes for your records to start after
  launch instead of failing at once.
- The check that stops an empty device from overwriting a full Vault
  counts conversations listed without a read, so a backup where nothing
  changed is not mistaken for an empty device. A conversation stored
  before activity stamps existed is trusted as unchanged only once a
  full read has happened on this computer.
- The conversations list no longer knocks on tidied lineage cells. Every
  refresh used to call each disabled generation of an AI and log a line
  for the failure; only connected generations are read now.
- A large AI's conversations list stops paying a long records read on
  every visit. The list kept on this device is written through for every
  conversation you record, continue or delete, so while it is fresh the
  memory page shows it without re-reading a thousand-conversation cell.
  Imports and restores mark it for a live read.
- The memory page's conversations tab can find by title, narrow to
  conversations made in the app, through the API, or imported, and
  select many at once: Select all takes what is shown, and one
  confirmation deletes the selection one conversation after another,
  each deletion signed into your chain as before.
- A project or tools session is recorded once, as the conversation you see.
  Before, every model call the session made on its way was also recorded
  as its own conversation, titled with your last message and badged API,
  so one session could leave dozens of near-identical entries in an AI's
  records. Requests from other apps through the API are recorded as before.

### Add-ons
- A skill added from Add-ons now shows "Update available" when its listing
  moves to a newer version, and one click reinstalls it from the listing.
  Before, only skills added from a branch link were checked, and a listing
  pinned to a newer commit never reached people who already had it.
- A listing claimed by its maker reads "Signed by @username" on its card.

### First run
- When the first model finishes downloading while you are on the home page
  with no question waiting, the app stays where you are: the card at the
  bottom says the model is ready and that your AIs can answer now, and no
  "is ready" message is written into a chat. A question asked while the
  download ran still opens the chat and answers the moment the model lands.

## [0.7.0] - 2026-09-04

### Highlights

- **Your AIs decide where a question goes, and you set the leaning.** An
  "Online and Offline" AI answers with a frontier online model by default
  and keeps a question on your device when a model here is better for it.
  One dial - Frontier-first, Balanced, Local-first - sets how much goes
  online, the online models are set by job (Everyday, Hard, Live web, Agent,
  Planning), health questions never leave, and new online models and
  providers arrive without an app update. See *Routing*.
- **A welcome that gets you talking in three steps.** One model picked for
  your computer, your first three AIs (a Personal or Work set, names and
  pictures yours to change), and a download that never blocks: ask while it
  runs and the answer arrives when the model lands. See *First run*.
- **Add-ons: characters, skills, tools and components, shared by their
  makers.** A complete AI character in one signed pack, know-how in the open
  Agent Skills standard, programs your AIs can work in, and the components
  this computer can get - all in one place in the app, each signed by its
  maker and reviewed before it is listed. Sharing your own is one button,
  signed with your Flowsta identity, with a status line that says where it
  stands. See *Add-ons*.
- **Tools and skills in chat.** Give an AI tools and skills from the chip
  beside the model chip, switch them on or off per AI, and set the same
  approvals as in projects; a tools turn speaks plainly and folds its steps
  underneath. See *Tools*.
- **Fine-tune, measured on your own machine.** Per-model context, expert
  split and speed-up file; Tune on this computer measures a handful of
  setups on your hardware and a Speed-Room slider picks between real
  numbers; per-AI creativity, word variety and repetition settings. See
  *Fine-tune*.
- **The truth matrix, in every build.** Settings › Help & diagnostics loads
  every downloaded model and checks the app's claims against what really
  happens: sizes, plain answers, generation settings, the helper and memory
  components, routing decisions on your own models, the thinking switch, and
  whether badges hold still while a model is loaded. See *Help & diagnostics*.
- **The Flowsta Vault, explained where it matters.** What it is (your
  identity on your own computer), what it does here (backups with one-click
  recovery, signed exports, online models the most private way there is),
  what it takes (free, about two minutes, 24 recovery words). See *Flowsta
  Vault*.
- **Billing you can predict.** A monthly allowance, the same rates past it,
  the card charged when accrued overage reaches $100 and at month end, and
  online models pause past your allowance until an invoice is paid. Your
  usage line sits in the header once you have a plan. See *Flowsta Vault*,
  *Other*.
- **Honest about what is loaded and what fits.** The header chip and the
  send path read the engine, never a remembered value; fit badges hold still
  during a tune; a model left mid-load by a crash no longer reads "too big"
  on the next launch; a file the engine cannot read is named as such. See
  *The app fails politely*, *Models*.

### Routing
- An "Online and Offline" AI now answers with a frontier online model by
  default and keeps a question on your device when a model here is as good
  for it. Questions that need the live web go to the search model, known
  hard ones to a stronger model, and health questions never leave.
- One dial replaces the old freshness setting: Frontier-first, Balanced,
  Local-first. Your earlier choice carries over. Settings shows about how
  many of your recent questions went online.
- A new Everyday slot names the online model that takes ordinary questions
  (GPT-5.6 Luna by default); one Hard picker covers code, math, reasoning
  and everything else; the recommended names now come from the router.
- A hard question thinks before it answers on a model that can; an easy one
  answers directly. A short follow-up stays with the thread's model.
- The router learns from what you do with answers - Redo on your device,
  Try this answer online, regenerate - by at most a point, never for health
  questions, with a reset in Settings.
- Keyword-free questions about current events ("is the bridge still
  closed", "what is the newest model") now reach the search model; a
  greeting with "today" in it no longer does.
- The optional helper model does the routing classification; without it
  the app no longer runs a check on the chat model before every question.
- The home page offers the helper from the second launch (after any
  NVIDIA engine offer); it installs the helper model and the small memory
  model together, privately, and never as part of the first download.
- The beta diagnostics matrix now also proves the small background
  servers answer, runs the routing battery on your own models (decide
  only, no credits), and checks that the thinking switch is honoured.
- A question with a clear live-web cue ("today", "latest", "weather")
  reaches the search model on every dial even when the memory model is
  not installed; with it installed the cue is still checked first.
- The matrix's fit column now shows the app's own grade, so a model that
  runs split between the graphics card and RAM reads as such, and the
  routing section reports progress and stops itself after fifteen
  minutes. Starting a background server for a model that is not installed
  fails at once instead of probing ports.
- A model's vision add-on is loaded only when you send an image, so a
  vision-capable model that fits your graphics card for text no longer
  reads "Too large" because of its eyes; the first image in a
  conversation loads them, and the model card says when they would not
  fit alongside.
- Routing decisions embed your question once instead of three times, a
  visible speed-up on Windows; the matrix's routing section allows
  twenty-five minutes and accepts a device answer that the registry
  scores above the everyday online model.
- Fit grades no longer credit a model that is not actually loaded, and a
  model running split between the graphics card and RAM only hands back
  the part that was on the card, so grades stay honest while the matrix
  runs or right after a model is unloaded. Fit assessments are reused for
  a few seconds and scan the models folder once, a large speed-up for
  routing on Windows.
- The router follows the online catalog: a model the catalog marks as the
  default for Everyday, Hard, Live web, Agent or Planning takes that slot,
  and a model's capability and tool scores come from the catalog when it
  declares them, so new online models and providers arrive without an app
  update. The built-in defaults remain the fallback.
- All calls to the app's own background servers share one connection,
  removing a per-call cost that made routing slow on Windows.
- A tools session says what it costs: the reply's model line names how
  many tools the AI carries and that their definitions ride every turn.
  An ordinary question asked with tools available is answered directly
  instead of being treated like a project task.
- On Macs without a graphics card, a model within a hair of the "full
  speed" line now reads full speed, matching how it actually runs.
- Timeless science questions ("why is the sky blue", "how do rainbows form")
  no longer read as needing the live web: the freshness check has evergreen
  anchors on the benign side, and the routing battery holds them to the
  Everyday model.

### First run
- A new welcome takes three steps: download the model picked for your
  computer, meet your three AIs (Personal, or Work with an Assistant, a
  Coder and an Analyst; name, picture and personality all editable), and
  go. The download never blocks: ask a question while it runs and the
  answer arrives the moment the model lands, with the progress shown in
  the message field and a note on every page.

### Models
- Nemotron 3.5 Lightning loads again. The maker replaced its download after
  our catalog pinned it, with a copy no current engine can read; the catalog
  now points at the copy that loads, and the Offline Models page says
  "Re-download needed" on a file the maker has replaced, instead of a green
  badge, with delete and download one click away.
- A model file the engine cannot read is now said in those words - in chat
  and on its card - and never as "too large for your graphics card".
- A download finished from an earlier session now fetches the model's
  speed-up file like a fresh download does, instead of leaving it as a link.

### Macs and engines
- The free-memory check reads memory the way macOS means it (free plus
  inactive and purgeable pages), sizes the file that will actually load,
  re-samples once before refusing, and no longer tells you to pick a
  smaller model. A settled Mac with plenty of headroom was refused a 2 GB
  model for as long as it stayed settled.
- A send that was refused no longer piles up unanswered turns for the next
  one: consecutive user turns go to the engine as one message (your
  records keep each as it happened). Strict chat templates rejected the
  pile, and the error blamed the model.
- An engine that stops answering is given ten minutes, then the reply is
  marked failed and the next send starts a fresh server; an MLX server that
  rejects a request is restarted before the next turn instead of wedging.
- The GPU safety net no longer counts a reboot, or a run that never reached
  the graphics card, as a crash. Four of those put a Mac on CPU.
- Engine changes apply now, not next launch: getting or removing a model's
  MLX version, removing the MLX engine, or installing the CUDA engine
  reloads the model you have open onto the engine that now applies.
- Speed is one number with one meaning on every engine - completion tokens
  over the time they streamed - and the tokens panel also shows the
  reading speed when the engine reports it. A model's card keeps separate
  measured speeds for MLX and the standard engine, and says which one
  chats are using.
- "Try GPU again" tries it now: the open model reloads on the graphics
  card at once instead of at the next launch.
- MLX preview: SwiftLM b700 - text-only Qwen 3.5 and 3.6 mixture-of-experts
  models are no longer mistaken for vision models.

### Projects
- An agent that opens a picture or a PDF no longer loses the turn to an
  engine error when its model has no vision. In an automatic mode the call
  goes to a downloaded model that can see, when one fits; otherwise the
  image becomes a note the AI can act on (a PDF can be read as text), and
  the rail says why the picture was not looked at - a line that stays
  readable after the steps fold and is kept in your records.

### Flowsta Vault - the path to backups and online models
- Settings and the Online Models page now tell the same story before the
  click: what the Vault is (your identity on your own computer, no
  password, nobody can lock you out), what it does for you here (backups
  with one-click recovery, signed exports, online models the most private
  way there is), and what it takes (free, about two minutes, 24 recovery
  words to keep on paper). "Get Flowsta Vault" opens the handoff page that
  says to come back to Your Own AI - both pages notice the moment the
  Vault is ready. "Pro feature" is gone; it is the optional plan.

### First run
- The welcome offers one model, the one graded best for this computer, and
  nothing that leads away from it. Close the app mid-download and the
  welcome picks the download up where it stopped the next time, never
  from zero; a download still running when you come back is joined, not
  restarted.
- Honest words for small machines: a processor-only pick says "good for
  everyday chat, slower on long answers"; a machine below what the
  smallest model needs is told so, in amber, with the optional online plan
  named as the fast route. The old "fast and efficient on your CPU" line
  is gone.
- The first question after a model loads pays only for its own words: the
  AI's instructions are read into the engine right after the load. While
  the model reads a question, the bubble says so after a few seconds
  instead of a generic thinking line.

### Projects
- Checks after edits. When the agent thinks a turn is done, the project's
  own check command runs first - a typecheck, check or lint script from
  package.json, cargo check, go vet, or ruff - and failures go straight
  back to the agent to fix before it finishes (two rounds at most). The
  outcome is written on the turn: "Checks passed (npm run typecheck)" or
  the errors that remain. Projects without a check command are left
  alone.
- Undo this turn. A finished turn that changed files offers "Undo this
  turn's changes" under its steps: every edit is put back, files the turn
  created are removed, files it deleted are restored - in any folder, with
  or without git. What was undone is written on the turn and kept in your
  records. This is what makes "approve everything" safe to pick.
- Reading a project's memory no longer holds up the agent's turn. The
  current memory is kept ready (and in an encrypted copy on disk for the
  next start); a new note updates it in place instead of throwing it away,
  and the records are re-checked in the background. A read that used to
  walk every memory revision - close to a minute on a busy machine - now
  answers at once.

### Tools - programs your AIs can work in
- Tools (Add-ons > Tools): MCP servers your AIs can use - Blender, a browser
  (Playwright), FreeCAD, Home Assistant, a 3D printer - listed in the
  directory and reviewed like every add-on. Chosen per AI; every action a
  tool takes goes through your approve step.
- Tools work in chat, not only in projects: an AI that carries tools runs
  its turns through the same machinery behind the scenes, with the same
  steps and approvals in the thread.
- A chip beside the model chip shows what the AI carries - tools and
  skills, an icon and a count each, nothing when it carries nothing. It
  opens one panel: every tool and skill installed on this computer with an
  on/off switch - the ones this AI carries are on, switching another on
  gives it to the AI right there - plus approvals
  for tools (Ask every time, Auto, Approve everything - remembered per AI,
  applied to the open session at once), and the Projects install when the
  helper is missing. Off keeps a tool on the AI; it just sits out - all
  tools off and the AI answers directly. Changes apply from the next
  message.
- A tools turn in chat speaks like chat: the AI says in one plain sentence
  what it is about to do, then answers in a few spoken sentences with no
  code or step lists; the steps fold under the reply and are recorded as
  before.
- A picture a tool returns (a Blender viewport shot, say) no longer moves
  the whole session onto the vision model for the rest of the turn; the
  session keeps its agent model and is told to check its work through the
  tool's text outputs instead.
- A session that carries tools asks for reading room before it starts:
  the tool descriptions alone take about 10k tokens, so a local model
  sized to a 16k window is reloaded at a bigger one when your computer can
  afford it, and told plainly when it cannot, instead of running out of
  room on the first big result.
- The tools workspace behind a chat is not a project: it no longer shows as
  an open folder in the header on other pages, and a reply from a tools
  turn is not offered to a folder memory.
- Install what it needs: a tool's requirements (uv, Git, Node.js, Python,
  Docker) are checked against your computer; one button shows every step
  that would run, runs them, and carries on to the add. Nothing runs before
  you see it. Tools that bring their source say what they fetch first.
- Settings a tool asks for - an address, a token, a printer - are described
  by the listing and filled in by you; kept on this computer, secrets
  encrypted, sent only to that tool.
- Blender: the app installs and enables Blender's own MCP add-on through
  Blender's extension installer, and says plainly that it turns on Blender's
  "Allow Online Access" setting, which the add-on requires - our connection
  to Blender stays on this computer.
- Each tool listing carries guidance for the AI (Blender: work in the open
  scene through the live connection, in small steps, never save unless
  asked) that rides into every session the tool is part of.
- A tool that fails to start is said on the turn, with the reason from its
  log, instead of the AI quietly improvising around it.
- Share a tool of your own: the recipe goes out signed with your Flowsta
  identity - never your settings or their values - and shared tools may
  start only through programs that verify what they fetch.

### Components and Storage
- Add-ons > Components is where this computer gets things: Projects, the
  engines for your hardware, the models behind memory, vision and OCR, and
  the programs tools need. Settings > Storage is where you manage them -
  location, what is installed, remove.

### Your AIs
- Advanced generation settings, per AI: creativity (temperature), word
  variety (top-p), rare-word floor (min-p) and the repetition brake
  (repeat penalty), under an Advanced fold in the AI's form. Empty fields
  mean the model default (shown in the box); a value applies to new
  replies immediately - two AIs on the same model can answer with
  different temperaments. Works for offline and online models.

### Fine-tune (for people who like to turn the dials)
- Tune on this computer measures with the card empty: the chat model is
  unloaded before the setups are chosen, so a full card no longer trims the
  list of setups.
- Every installed model has a Fine-tune on the Offline Models page:
  context size, MoE expert layers in main memory (0 = everything on the
  card), and the speed-up file on or off - for this computer only. Empty
  fields mean the automatics decide, shown in the box; the fit grade,
  the router and "runs at" all follow an override, and Save reloads the
  model right away when it is the one running.
- Settings > Engines gained "Fine-tune this computer": worker threads and
  the machine-wide generation layer (creativity, word variety, rare-word
  floor, repetition brake) that every AI inherits unless it sets its own.
- Tune on this computer: the Fine-tune dialog can measure a handful of
  setups on your own hardware - context sizes, the expert split, the
  speed-up file - a few minutes, chats paused, the model loaded
  repeatedly, each setup timed by the engine itself. A Speed-Room slider
  then picks between the measured setups, with the real numbers under
  it; Save keeps the pick. Nothing runs without the click.

### Records
- A turn taken while your records are still starting, or while they are too
  busy to answer, is recorded once they are - it used to be lost.
- The conversations list can no longer be emptied by a slow read after
  launch: a read that does not answer keeps the saved list.
- Leaving the chat while your AI is mid-turn asks first.

### Words
- "Flowsta identity" everywhere, never "account" or "name"; the signed-in
  page is /dashboard.

### Add-ons
- Tools (Add-ons > Tools): MCP servers your AIs can work in during a
  project - Blender first, with a one-button setup that checks what it
  needs and fetches the server only when you say so; or add any server of
  your own (a program to run, or a local address). Chosen per AI in the
  new Tools section, handed to the agent for that session; every action
  goes through the approve step.
- Share it with everyone. An AI's Export dialog is now two choices, Share
  publicly or Export to file, both signed with your Flowsta name (the Vault
  status sits under them); a skill's card offers the same share. Both go to
  the public add-ons directory, and the app shows where a share got to
  (checking, waiting for a look, listed, or not added with the note left
  for you) on the AI's edit form and the skill's card: the app signs the pack or
  the skill folder with your Flowsta identity and files it for review
  under your Flowsta name - no GitHub account, no upload site. Once it is
  on the listing, everyone's Characters and Skills pages list it, with your
  name on it. Free listings for now.
- The Characters list and the Recommended skills read the directory when
  it answers, so shared add-ons appear without an app update; the built-in
  lists remain the fallback offline.
- Skills. A skill is a folder of instructions an AI reads when the work
  calls for it (the Agent Skills open standard: SKILL.md plus supporting
  files). Add-ons > Skills lists what is installed and adds more from a
  folder, a zip file, or a link - a GitHub repository is pinned to the
  commit it points at today. Skills work in projects (the AI picks one by
  its description) and in chat, where the AI carries a short list of its
  chosen skills and the full text of the one that fits the question, so a
  few skills stay cheap (each card shows what a skill costs when used). A
  skill does nothing until you give it to an AI - "Used by" on its card,
  or Your AIs > edit > Skills; a freshly added skill opens that picker. A
  skill is text - adding one never runs anything; one that ships programs
  says so.
- Proof on the turn: a chat reply's model details now list the skills
  that rode with it, and a project step that reads inside a skill says
  "Using skill: name" instead of "Reading SKILL.md".
- Each skill card can show its SKILL.md, says when the source branch has
  moved on ("Update available") with a one-tap update, and lets you choose
  which AIs use the skill from the card itself.
- A Recommended list inside "Add a skill": open-standard skills we have
  read and pinned (Holochain development, debugging, incremental
  implementation, decision records, front-end design, refining an idea,
  internal communications, a second look before you act) - knowledge
  only, permissive licenses, sized for a local model. One tap installs
  exactly the reviewed version.
- A project that brings its own skills (.claude, .agents or .grok skills
  folders) shows "N skills" on its pill in the header.
- yourownai:// links open the app at the matching page; a skills link
  arrives with the source filled in, ready to add.
- Characters. The eight from yourownai.net in one list - complete AIs
  with a personality, a portrait and starting memories, signed by Flowsta.
  "Make it mine" creates the AI here, the same way Import AI does, and it
  lives in Your AIs from then on; the listing stays for the next one.
- Add-ons has its own place in the menu, with four kinds: Skills, Tools and
  Characters for your AIs, and Components for this computer.

### Honest about what is loaded and what fits
- Fit badges no longer move with what the app has loaded: a tune run or the truth matrix holds the graphics card with its own test server, and the grader now hands that footprint back the same way it does for the running chat model. Before, every grade taken during a tune read an empty card that was full, and models running at full speed were badged "Too large".
- A model left mid-load by a crash, a force quit, or a power cut no longer reads "too big" on the next launch. The automatic reload is skipped once and the first message loads it; a normal quit clears the marker; and the red chip in the header names the real reason (too big, not loaded, can't be read, engine crashed) instead of one word for everything.
- The model chip in the header and the send path now trust only what the engine reports as loaded, never a remembered value: a chip is green only when that model is really serving, orange while it loads, and a message loads the model when the engine has none. A load that fails for an unknown reason says so, instead of guessing "too large".

### Help & diagnostics
- The truth matrix in Help & diagnostics is available in every build, not only betas, and its description now covers what it checks: model loads and answers, the helper and memory components, routing decisions on your own models (decided only, nothing sent, no credits), and the thinking switch. The records cell census stays in beta builds.
- The truth matrix checks grade drift: it loads the largest full-speed model through the app's own path and grades every model again; a badge that changes while a model is loaded is reported as a failure.

### Billing
- The online usage line in the header ("$0.68 used · $20 included") is on by default once a plan exists, so the person paying sees their spend from the first online turn; the switch in Settings › Your Flowsta Account turns it off. Free and signed-out users never see it.

## [0.6.0] - 2026-08-25

Your AIs know you better, run bigger models on the machine you already
have, and choose between them by what actually runs well on it.

### Highlights

- **Your AIs know you as a whole, not as a list.** From what they have
  learned, they keep a short summary of who you are - "How your AIs see
  you" - written on your device and rewritten as things change. You can
  read it any time, and if it is wrong you fix the fact it came from and
  it rewrites itself. Every fact is yours to edit or forget, traceable to
  the conversation it came from, and none of it leaves your machine. See
  *Memory*.
- **Bigger models on the machine you already have.** Mixture-of-experts
  models split between your graphics card and main memory - measured 4.5x
  faster on an 8 GB card - and the catalog now has a mixture-of-experts
  for every size of machine, from a 4.8 GB file for 12 GB laptops to
  753B for workstations. See *Big mixture-of-experts models* and *New
  models*.
- **Routing that measures, not assumes.** On your device, the app times
  how fast each model actually runs on this computer as you use it, and
  picks by those numbers - not a spec sheet. Online models follow your
  preferences instead. See *Routing*.
- **It fails politely.** The first-run recommendation sizes to your whole
  machine, a load that cannot succeed is refused with a plain sentence,
  and the app never crash-loops on a model that took it down. See *The
  app fails politely*.
- **Models live where you say.** Store models on any drive, with free
  space checked before every download. See *Model storage*.
- **Records that tell the truth.** A conversation is in your records the
  moment you send; a stopped reply is kept and marked. See *Your
  records*.
- **Apple Silicon: MLX engine, as a preview.** Optional, per model, chats
  only, no speed promise. See *Apple Silicon*.

### A damaged model file can't take the app down

- A model file that is incomplete or corrupted (a browser download that
  stopped early, a copy that went wrong) could crash the app at startup
  while it looked through your models folder. Every model header is now
  read within hard bounds; such a file is listed as "Damaged file" with a
  delete button, is never loaded or offered, and downloading the same
  model again replaces it.
- A finished download is checked to read as a model before it gets its
  final name.

### Big mixture-of-experts models run on small graphics cards

- A mixture-of-experts model bigger than your graphics memory now runs
  with its rarely-used parts in main memory and the rest on the card,
  instead of being refused or crawling. Measured on an 8 GB RTX 4060 Ti
  with 32 GB of RAM: Qwen3.6 35B-A3B went from 6 to 26 tokens per second,
  gpt-oss 20B from 14 to 23, and the 35B loads in seconds instead of most
  of a minute. The gate is main memory: a 32 GB machine qualifies for the
  35B, a 16 GB machine is told so honestly. The split is sized from the
  model file itself - as many of the model's expert layers as fit stay on
  the card, the rest go to main memory - so a bigger card keeps more.
  Model cards say "Runs here - split with main memory", and "Best for
  this computer" can recommend these models.
- Downloaded models show this computer's measured generation speed
  ("~27 tok/s measured") once you have used them - your number, not a
  benchmark's.
- A reply's tokens-per-second now comes from the local engine's own
  timing, so a short one-line answer no longer reads as tens of
  thousands of tokens per second.
- Models that always think before answering (LFM2.5) now answer directly
  in chat and think in Report mode, so a short question never ends inside
  the model's reasoning with nothing visible. gpt-oss replies no longer
  stop at the end of its reasoning: one of the app's generic stop markers
  was the same token gpt-oss uses to close its reasoning channel, which
  cut every reply off before the answer. gpt-oss is no longer used for
  memory extraction, which it cannot format.

### New models - mixture-of-experts for every size of machine

- Two workstation-class additions for very large machines: **DeepSeek V4
  Flash** (284B mixture-of-experts, 13B active, 1M context; 128 GB+ of
  main memory) and **GLM-5.2** (753B mixture-of-experts; 384 GB+). Both
  ship as multi-part files: the app downloads the parts in order (each
  part resumes on its own), shows "part 2 of 3", treats the set as one
  model, and keeps them off machines that cannot run them.
- Every model file's layout is now checked against its size when it is
  read, so a download cut off inside the weights - not just in the header
  - shows as damaged instead of failing to load.
- Where the maker ships a speed-up file for a model (Nemotron 3.5
  Lightning's multi-token head, DeepSeek V4 Flash's DSpark draft), the
  app downloads it after the model, keeps it beside it, and the engine
  uses it to answer faster - several drafted tokens checked per pass,
  which matters most when a model's experts live in main memory. A model
  downloaded earlier offers "Get its speed-up file" on the Models page.
- The split between graphics card and main memory learns from your
  machine: after a model loads, the app measures what the card actually
  held and uses that for the next load, so it settles on the most the
  card can carry. If a split ever runs out of graphics memory, the app
  retries at once with the experts in main memory instead of reporting
  the model too large.

- Four additions to the offline catalog, all mixture-of-experts and all
  running on the new split-memory path: **LFM2.5 8B-A1B** (Liquid AI -
  a 4.8 GB file for 12-16 GB machines, the first MoE that fits them),
  **Granite 4.0 Tiny** (IBM - 3.9 GB, a 1M-token context, Apache-2.0),
  **Nemotron 3.5 Lightning 30B-A3B** (NVIDIA's August 2026 reasoning
  model, for 32 GB machines) and **Ling-mini 2.0** (Ant Group - 16B-A1.4B,
  MIT, for 24 GB machines). LFM2.5 asks you to accept Liquid AI's license
  once before its first download.

### Apple Silicon: MLX engine (preview)
- Macs with Apple Silicon can add an optional MLX engine (Settings >
  Engines, about 50 MB, checked against a pinned release before it runs)
  and then fetch MLX versions of supported models - 15 in the catalog,
  from Ministral 3B to Qwen 3.6 35B - with "Get the MLX version" on a
  downloaded model's row, and an MLX chip on catalog cards once the engine
  is installed. Chats run on MLX once a model's MLX version is installed;
  project work, images, memory and everything else stay on the standard
  engine, and your existing model file stays. Whether MLX is faster
  depends on your Mac - the app makes no promise, and nothing changes
  unless you install it. Remove on the engine card puts everything back.
- MLX downloads resume file by file, show live progress, and pick back up
  after navigating away or restarting the app.

### Model storage
- Choose where models are stored - and not just chat models: vision files,
  speed-up drafts, engine packs, OCR models, and the Build agent all live in
  the same folder and move together. The control is on the offline models
  page and in Settings > Components. It shows how much is stored and how
  much room the drive has, with a Change button that moves everything to a
  folder you pick - a second drive, an external SSD. Downloads follow, moves
  roll back safely if interrupted, and if the drive is missing later the app
  falls back to its default folder until it returns.
- Downloads check disk space up front and say plainly what is missing
  ("needs 22.4 GB free on the models drive, 9.1 GB available") instead of
  failing mid-file with "no space left".

### Downloads
- A resumed download now proves it is continuing the same file it started
  (If-Range): if the model was re-uploaded upstream in between, the download
  starts over instead of stitching two versions into one broken file.
- A model file the engine rejects ("layout doesn't match") is reported in
  those words with the fix (delete and re-download), sits out the session,
  and no longer counts against the graphics card - two rejections of one
  bad file could previously switch the whole app off CUDA.
- If CUDA was ever switched off by the safety ladder, the notice offering
  "Try GPU again" now stays available instead of appearing only once.

- Several models can download at once, each card with its own progress
  and button. Starting a second download used to make the first card look
  idle.
- Coming back to the Models page shows a download's real progress right
  away, and a download the app was closed in the middle of picks itself
  back up from where it stopped.
- A vision model is two files; the card now says which one is in flight
  ("Downloading model · 1 of 2", then "Downloading vision support · 2 of
  2"), shows downloaded of total, and the Download button states both
  sizes up front ("3.2 GB + 0.9 GB vision") - the bar no longer looks
  like it started over.

### Routing
- The GPU + RAM split now checks how much of a mixture-of-experts model
  actually fires on every token. Catalog models activate a few percent -
  their experts are cold mass and the split is fast. A converted
  "surgery" model that activates most of its width gets the honest
  "Runs slower" grade instead of a promise the hardware can't keep
  (it still runs if you pick it).
- Project work: local picks for agent sessions rank tool capability first (the speed lean only decides between equals); a local model counts as ready for agent work only when it fits fast and, once measured here, keeps 8+ tokens a second - the same bar for side-work on this device and for "keep whole project sessions on this device". When a session goes online by default while an equally capable local model is ready, the Model button says so.

- The Auto modes now judge models by how they actually run here, not by
  where their weights sit: a mixture-of-experts model running GPU + RAM
  counts as running well (it no longer loses to a small model just for
  using main memory), and a dense model that does not fit the graphics
  card is honestly "too large" instead of "runs slower".
- "Prefer fastest" ranks by each model's measured speed on this computer
  once you have used it; a model that is slow to load here must be
  clearly better before it replaces the one already loaded; and a
  question bigger than a model's reading room goes to a model that can
  hold it.
- Settings > Routing shows your models as routing sees them - how each
  runs, measured speed, load time, reading room, capability scores and
  project readiness - next to the recent decisions. Nothing new to set.

### Memory
- Memory is now two things, not four: each AI has ONE memory (entries you've
  given it, and moments it's learned with you), and what every AI knows
  about you lives in ONE place - Your Memory. Project sessions' notes are
  now called project notes, so "memory" always means those two.
- Your AIs now keep a short summary of who you are - a few sentences
  written on your device from your remembered facts and notes, shown at
  the top of Your Memory ("How your AIs see you") and given to every AI
  alongside the facts. It rewrites itself in the background as your memory
  changes - including updating things that have since happened - so if it
  is ever wrong, fix or forget the fact it came from and it follows.
  Duplicate learned facts tidy themselves up along the way. Nothing
  leaves your device, and pausing memory pauses this too.

### Reading room follows the turn
- A long attachment or a long conversation no longer fails with a raw
  "exceeds the available context" error. Before sending, the app checks
  whether the running model's context can hold the turn; if this
  computer can afford more, it reloads the same model with more room
  first - you see the usual loading hint - and then sends. If the
  server still finds the turn too big, the app grows to the exact count
  and sends again by itself.
- When nothing this machine can afford would hold it, the app says so in
  plain words - how much room the turn needs, how much the model is
  running with - and offers what the AI's mode allows: an
  online-and-offline AI can send it to an online model that holds it (an
  explicit choice for that turn, since an attachment would leave your
  device); an offline-only AI is never sent online quietly - the offer is
  to switch it to Auto - Online and Offline first; a pinned model gets
  "let Auto choose here". Health questions stay on your device whatever
  the size, and the online offer only appears when your plan includes
  online models.
- In Auto - Online and Offline, a turn too long for every model on your
  device routes to an online model that can hold it by itself (long
  conversations; attachments only with consent), and the reply says why.
- Models can now run with up to 131,072 tokens of context where the
  hardware carries it (the ceiling used to be 32,768 for every model, no
  matter the card or the model's own limit) - always sized against your
  graphics memory and clamped to what the model was trained for.
- The context cost of hybrid models (the Qwen 3.5 family, Nemotron 3.5,
  Granite 4, LFM2.5) is now counted from the layers that actually keep
  attention, not every layer - they were being charged several times
  their real cost, which kept them at smaller contexts than the card
  could carry and under-graded their fit.
- The attachment meter counts with the running model's own tokenizer and shows its real context, with the room the app can make for a longer turn - chips go amber when a reload will hold them and red only when nothing on this machine can.

### The app fails politely
- The first-run recommendation now sizes to your whole machine, not just
  the graphics card: a model that fits the card but not the system's
  memory is no longer offered. A big card in a machine with little memory
  used to be handed a model it could not load - and the app went down
  silently, every time.
- A model load that cannot succeed is refused with a plain sentence
  ("Not enough free memory to load this model safely right now - 1.4 GB
  free, about 2.7 GB needed. Close some other apps and try again, or pick
  a smaller model.") instead of the app vanishing.
- If the app ever stops mid-load, it will not automatically retry the
  same model on the next start - the crash loop is gone. Picking the
  model yourself still gets a fresh attempt.
- Mixture-of-experts models are labeled as such in the catalog (Ornith
  1.5's 35B is now "35B-A3B (MoE)"), which is also what unlocks their
  GPU + RAM split on cards they do not fit.

### Conversations

- The conversations list is ordered by last activity: continue a chat or
  a project from days ago and it comes back to the top, with the time of
  its last turn on the row (hover shows when it started). With more than
  one AI, a row of their avatars at the top filters the list to one AI.

### Projects
- The Projects tab (project notes shared by all your AIs) loads in a
  fraction of the time on installs with a long history: every AI's
  records are read at once instead of one after another, the last list
  shows instantly when you come back, and the "warming up" message only
  appears while records are genuinely still warming after launch.
- Project memory is now called project notes everywhere, and the Projects
  tab explains what projects are when you have none yet.
- A read of your records that stalls now gives up after a minute with a
  clear error instead of hanging the page.

### Code in replies

- Short code blocks (up to 14 lines) now stay right in the reply where they
  were written. Longer code is lifted into the code panel, and its first
  lines show in place, fading into a "Show all N lines" chip - so a reply
  can never read as if its code went missing
- The app's helper programs start with their console windows created
  hidden: no flash, and no Windows Terminal error dialog on machines where
  Windows Terminal is the default terminal. Helper programs left behind by
  an earlier launch that did not finish are cleaned up more thoroughly at
  the next start.

### Your records
- A conversation exists in your records from the moment you send your
  first message: it appears in the conversations list while the reply is
  still being written, and your words are kept even if the reply is
  stopped, fails, or the app closes mid-answer. (Nothing used to be
  written until the reply finished.)
- Stopping a reply keeps what was written so far on screen, marked
  "Stopped here", and records it as far as it got, flagged as stopped -
  so your records show the conversation as it actually happened.
- History stays reachable even when older storage generations are switched
  off - reading your records no longer depends on every generation being
  awake at once.

- Replies from online models now record the provider's own fingerprint
  for the backend that answered (when the provider sends one), alongside
  the model name: the provider's claim, inside your encrypted record.
  Offline replies already carry the hash of the exact model file.

### Other
- Loading a model now shows its proper catalog name ("Qwen 3.6 35B-A3B
  (MoE)", not a cleaned-up file name), and when a load takes more than a
  few seconds, short lines explain what the wait is - the model moving
  into memory, once - and that it stays loaded for the questions after.
  Fast loads show none of it.

- "Your AIs can now go online" shows once, the moment a plan activates.
- Removed the disabled records-tidying command.
- The Models page's picks for this computer rank by where a model would
  run first - on the card, then split with main memory, then processor -
  the same order the first-run recommendation uses, so both screens name
  the same model for the same machine.
- The offline models page carries the same header controls as every
  other page, Conversations included.

### Elsewhere
- Every model, offline and online, now has its own page at
  yourownai.net/models - with a check of what runs on your machine, the
  same sizing the app uses.

## [0.5.1] - 2026-08-21

### Quieter at launch

- Signed out, the app no longer contacts Flowsta's relay at launch. The
  online model catalog loads when you open Online Models or a model
  picker, or when you sign in - online is a choice you make, and the
  network traffic now says the same.

### Signing exports

- Signing an exported conversation with your Flowsta identity now
  handles the app's link to your Vault right in the flow: if the Vault
  doesn't recognize the app yet, it asks you to approve the link, then
  signs. Previously an unlinked install was refused with the Vault's
  policy message and the receipt saved unsigned.

### Fixes

- A model load can no longer leave the app showing "loading" forever -
  a load that doesn't finish reports itself and lets you carry on.

## [0.5.0] - 2026-08-20

### Your health questions, your choice of model

- Health questions are answered on your device by default, and you now
  choose which of your downloaded models answers them - Settings >
  Routing. Downloading a medical specialist offers the switch once.
- If you prefer an online model for health questions, that is your
  choice too - and the app asks before each question leaves your
  device, every time, unless you tell it to stop asking. Health images
  never go online.

### Agent permissions: one simple choice

- **Your AI can run ordinary project work without asking.** One
  three-level choice: Ask every time, Auto - ordinary work inside the
  project folder runs unasked while risky, irreversible, or
  outside-the-folder actions still ask - or Approve everything.
  Settings > Agent sets the default; the project chip in the header
  switches one project live, and a project's own choice sticks.
- Whatever you choose, every action goes in your records: automatic
  allows show as receipts on the rail, and each turn keeps a ledger of
  everything the agent was allowed to do. Permission answers record
  the decision, its scope, and how it was answered.
- Needs the Your Own AI Build update offered in the folder menu and in
  Settings > Components.

### Projects: the working session, reworked front to back

Working in a project with your AI got the deepest pass of this
release. The goal, in one line: you always know what your AI is doing,
and nothing it does makes you wait.

- **The rail always shows life.** The activity indicator sits at the
  true tip of the turn, so a long think after a spoken paragraph never
  looks dead. A conclusion your AI speaks mid-turn is never buried
  behind silent steps - it becomes the answer. A finished turn's
  summary says when its background task is still running, and the rail
  shows what that task is doing while the agent waits on it.
- **Nothing holds up your turn.** Remembering something for a project
  happens in the background, project memory opens instantly with
  cached and indexed reads, and reading the project's own memory no
  longer asks permission.
- **The project menu is rebuilt**: the project's name and live status
  in plain words, permissions as one control with its meaning always
  visible, and memory and close as clear tiles. A stopped project can
  be reopened right there.
- **Web, on your terms.** The Build agent's web search works through
  the AI's own routing - an offline-only AI stays off the web in
  project sessions, and says so. A silent online call is named for
  what it is: waiting on the provider.
- Opening a project conversation lands on its last message, and its
  history is whole - a conclusion spoken before silent steps shows as
  the answer even for conversations recorded before this release.

### Your records, fast and honest

- **The conversations drawer opens instantly.** Every AI's conversation
  list is kept as an encrypted local copy that shows immediately - even
  right after launch - while live reads refresh it in the background. A
  slow read never blanks what you can see, and deleting a conversation
  disappears from the list at once.
- An AI now always finds and keeps its existing records after launch -
  previously a slow start could leave an AI beginning a fresh set,
  with its earlier conversations present but out of view.
- Opening a conversation lands on its last message, names the
  conversation it is opening, and if your records don't answer in
  time it says so - nothing is lost - instead of showing an empty
  chat.
- Every memory surface says your records are warming up after launch
  instead of claiming "nothing yet" about records that exist.
- Loading spinners no longer slow the app down on machines where
  animations are expensive - pages stay responsive through the whole
  warmup.

### Models

- **The offline models page opens with "Best for this computer"** - one
  pick per activity (coding with you, everyday chat, seeing images,
  health questions), each chosen from what your machine can actually
  run, with download in place. The health pick can become your
  health-questions model in one tap. Downloaded models are now a
  compact list with your disk total, collapsible out of the way.
- **Every model card says who made the weights** - the maker, who
  packaged the files, and for community builds, what they are based on
  and how they differ.
- Recorded conversations now carry a fingerprint of the exact model
  file that answered, alongside its name - proof of which weights
  produced a response, sealed in your records.
- New in the offline catalog: Ornith 1.5 (the 35B now sees images),
  the Qwen 3.8 Distilled family (2B, 4B, and 9B - strong small models
  for modest hardware), Qwythos v2 (the repetition fixes), and Qwen
  3.8 Uncensored (27B, with the vision add-on).
- New online: GLM-5.3.
- Fixed: the Qwen 3.8 27B download had stopped working after its
  publisher renamed the file.
- Online chat turns send a per-conversation cache key, so consecutive
  turns reuse the provider's cache and bill at the cached-input rate;
  Online Models shows that rate.

### App updates

- The app can now tell you when a new version is out - a quiet note on
  the home screen linking to the download page, once per release.
  Nothing about you or your machine is sent; it reads one public file.
  Turn it off in Settings > Help & diagnostics.

### Fixes

- The hero "Continue" line shows its state the moment you click - a
  spinner while it opens, and the records-warming message when your
  records are still loading after launch.
- Long command lines in a turn's summary stay inside the window.
- The working rail's thinking indicator no longer occasionally doubles.
- Embedding inputs are capped to the model's context so one long query
  cannot fail a whole recall batch.

## [0.4.1] - 2026-08-16

### Offline models load on every Windows install

- **Fixed: on Windows installs outside the C: drive, the bundled engine
  could not start, so offline models never loaded** - the app reached
  "Starting server with model" and went silent. The engine was located
  through a path resolver that fails on custom-drive installs; it is now
  found relative to the app itself, the same way the record-keeping
  engines already were. Thanks to the tester whose patient diagnostic
  reports over three days led us to it.
- Graphics-card probes are bounded: a driver that hangs while enumerating
  devices no longer stalls every model load - after 15 seconds the load
  continues on the processor.
- Every way a model load can fail is now named in the diagnostic report,
  including a server that starts and produces no output at all.

### Deleting a conversation works for every AI

- **Fixed: deleting a conversation from an AI's records did nothing** for AIs
  created after the app first learned to delete - new AIs, AIs restored
  from your Vault, and every fresh install. The ability is now given to
  each AI's records the moment they are set up, existing ones are brought
  up to date on the next launch, and a delete that fails says so instead
  of closing quietly.

### Your records, warming up honestly

- After launch, the Memory page, the conversations drawer, and the home
  screen's "Continue last conversation" all show that your records are
  still warming up instead of an empty list, a false zero, or a dead
  click - and open the moment they are ready.
- Warmup copy says "ready", not "online" - these records never leave your
  device.

### Attachments

- Attached documents appear as file chips in your message, never as their
  extracted text - in regular chats and in project sessions alike.
- Attachments stay on your device unless "Send attachments to online
  models" is on. The setting now lives in Settings > Routing, because it
  decides both where the message goes and what may leave the machine, and
  the one setting governs regular chats and project sessions.

### Agent sessions, seen clearly

- Background work is named and visible: condensing working notes,
  extracting memories, and scripts still running in the background stay in
  the rail - even across a stopped and restarted turn.
- The rail names the real tool behind an agent's action ("Remember
  something for this project") instead of a generic "Use Tool".
- Agent sessions start faster: the online model list is cached for a
  minute instead of being fetched on every step.

### Routing and models

- A paused model is out of automatic routing's reach until you resume it,
  and the pause and resume tooltips say exactly that.
- Signed-in online accounts stay signed in as the service rotates their
  sign-in tokens.

### Under the hood

- Rust dependencies audited and updated with the record-keeping crates
  left byte-identical; the dependency lockfile is now committed so every
  build is reproducible.
- Front-end build tooling updated; the development build targets the same
  JavaScript level as the production build.

## [0.4.0] - 2026-08-15

### Qwen 3.8-27B, offline with vision

- Alibaba's newest open model joins the offline catalog - frontier-class
  coding, math, and reasoning with built-in thinking, Apache-2.0 licensed.
- Hybrid attention keeps long documents fast, with a 262K context window.
- An optional vision add-on lets it see images you attach.
- Best on 24GB-class graphics cards, or 32GB RAM on the processor.

### Your records now work on macOS

- Fixed: on Mac, the record-keeping engine crashed the first time it set
  up an AI's conversation records - every macOS install was silently
  affected, and new chats were never saved to your records.
- The cause was missing security entitlements on our bundled engine; it
  now ships with the same set Holochain's own desktop apps use, and
  records set up in seconds on first launch (confirmed on Apple Silicon).
- If your Mac ended up in "Running on CPU for stability" after
  force-quitting the broken app, one click on "Try GPU again" restores
  full speed - and macOS now tolerates force-quits without tripping that
  safety net.
- Huge thanks to the tester whose codesign-level bug report led us
  straight to it.

### Switch models where you are

- The model name on every AI card is now a switcher - click it to change
  that AI's model in place.
- A quiet chip beside the chat's Ask row shows the current model
  arrangement and switches it in one tap (Settings > Appearance can hide
  it for a bare chat).
- Same choices everywhere: automatic routing modes, your offline models
  with their fit dots, online models, or your own connected server.

### Honest on every graphics card

- When a graphics driver can't actually run models, the app now detects
  it, switches to your processor automatically, and says so plainly - with
  a driver-update hint when one would genuinely help. "Model too large" is
  no longer misused for driver failures.
- The optional NVIDIA CUDA engine is only offered on cards it supports.
- Model recommendations, fit badges, and context sizing all plan for the
  processor when the graphics card is out of play.
- Windows engine downloads are now code-signed.

### Under the hood

- Inference engine updated to llama.cpp b10435 - fixes Muse Glimmer
  occasionally losing a trailing tool call in agent work, plus sharper
  tool-call parsing for Qwen models.
- Automatic model picks no longer grab a bigger model while your current
  one is still loading - fit is judged as if the slot were free, so
  balanced routing stays balanced.
- On slow or busy machines, record setup now waits out the storage
  engine's warmup instead of showing "records couldn't be set up" too
  early.
- Diagnostic reports on macOS now include the actual crash cause from
  system crash records.

## [0.3.0] - 2026-08-13

### Muse Glimmer 30B, on your own hardware

- Meta's Muse Glimmer 30B joins the offline catalog - chat, image
  understanding, and real agent work in your project folders, running
  entirely on your device.
- Works on NVIDIA and AMD consumer graphics cards (optional
  high-performance NVIDIA engine available in-app).
- Inference engine updated to llama.cpp b10355.
- Reasoning strength adapts to the question - quick answers stay quick,
  hard problems get deep thinking.

### Bring your history

- Import your conversations from ChatGPT, Claude, and Perplexity exports.
- Import coding sessions from Claude Code, OpenCode, Codex, Cursor, and
  Aider - most auto-detected with one click.
- Adopted conversations keep their original dates, and your AIs remember
  what's in them.
- Your Memory page: filter learned facts by import, forget any batch in
  one click.

### Online models

- Grok 4.6 and Grok 4.6 (Web) available the day they launched - with
  support for the restored reasoning dial.
- DeepSeek V4 now serves its full 1M context; catalog shows every model's
  real context and release date.
- Online chats stream noticeably faster - connection reuse, lighter checks
  before the first token.
- Model cards show which shelf each model belongs to (chat, web search,
  coding) and sort correctly by newest.

### Smarter on your hardware

- Context size is now chosen from your graphics card and memory together -
  agent sessions get the room they need (fixes project work dying at 8K
  context on 32GB machines).
- Downloaded model cards show how each model fits this machine: full
  speed, runs slower, or too large - plus trained context vs what it runs
  at here.
- Auto model picks are fit-aware end to end: a model that struggles on
  your hardware hands off to one that runs at full speed, except while a
  project is open so your session's model stays warm.

### Diagnostics and reliability

- One-click diagnostic report (Settings > Help & diagnostics) - system,
  models, routing decisions, crash records; redacted, saved locally, never
  uploaded; also copyable straight to the clipboard.
- If the app ever gets stuck starting, the loading screen offers to save
  the same report - no working app required.
- The report lists every model file's health, so a damaged download can't
  hide.
- One app instance, enforced - a second launch or a leftover process can
  no longer break startup.
- Faster startup on machines where the record-keeping engine takes time
  to warm up.
- The NVIDIA engine and the Your Own AI Build agent both gained proper
  update flows for future releases.
- Copy buttons work reliably on Windows everywhere in the app.
- Windows installer is code-signed; an MSI package is now published
  alongside it.

## [0.2.0] - 2026-08-06

### Changed
- **Projects are dramatically faster.** Model metadata is now cached
  instead of re-read on every step - agent steps that took close to a
  minute on modest hardware now land in seconds, and opening a project
  is near-instant.
- **GPT-5.6 Sol drives project work by default**, and your own model
  picks from Settings now apply to project sessions too (they were
  silently ignored before).
- **Model choices respect your hardware honestly.** Recommendations
  count the memory that's actually free, integrated graphics is sized
  as what it is (with a truthful "Integrated graphics" card badge), and
  automatic picks prefer a model that runs comfortably over a smarter
  one that barely loads.
- **Privacy-first routing means what it says.** With the online lean
  set to privacy-first, hard questions stay on your device and only
  genuine live-web needs go online.
- Gemma 4 downloads use Google's official builds carrying their July
  refresh (better tool use, wider vision); the larger variants now
  show their true 256K context. Existing Gemma downloads keep working -
  re-download to get the refresh.
- The app opens at a roomier default size, the Your AIs cards say
  "Edit" where before there was only an icon, and every
  project-readiness notice says exactly what to look for offline: a
  model marked "Agentic" on the Offline Models page.

### Added
- **See your plan usage in Settings** - spend against your monthly
  allowance, with an optional live ticker in the header (off by
  default).
- **System Information with "Copy for support"** - everything that
  determines model fit, copyable in one click, with nothing personal
  included.
- **Project sessions warn before they can't work**: opening a folder
  with an offline-only AI now tells you up front if no downloaded
  model can drive project work, or if the capable one won't fit
  comfortably on your hardware.
- **Only one copy of the app runs at a time** - launching it again
  focuses the open window instead of starting a second instance that
  would fight the first over your models and graphics memory.
- Older log files are kept when the log rotates, so a problem's
  history survives an app restart.

### Fixed
- **Editing your selected AI now applies immediately.** Before, an
  open chat kept the AI's previous settings until you switched away -
  including its online/offline mode, which could route a message
  online after you had chosen Offline Only. Fixed, and this class of
  routing promise is now verified automatically across nearly two
  thousand setting combinations before each release.
- A model that crashed the app while loading is never automatically
  loaded again on the next start - no more crash loops that required
  deleting files by hand.
- A model too slow to load says so clearly and isn't retried that
  session, instead of failing with a raw error code.
- Models whose chat format can't support project work are no longer
  offered for it, whatever their name suggests.
- The "permission needed" button scrolls to the permission card
  instead of past it.

## [0.1.1] - 2026-08-04

### Fixed
- **Offline models load for every Windows user name.** On Windows accounts
  whose user folder contains non-ASCII characters (u with umlaut, Turkish
  letters, and friends), every offline model failed to load with a
  misleading "too large for your computer's memory" message. Model files
  are now opened in a way that works for every profile path, and a file
  that genuinely cannot be opened says so instead of blaming memory.
- **Restoring your Vault key works reliably on Windows.** Adopting the key
  from your Flowsta Vault could leave the app without a working
  conversation engine until reinstall. The restore now stops everything
  cleanly first, verifies the old state is fully released before switching
  keys, and aborts safely - changing nothing - when it cannot.
- Factory reset and app exit fully stop the background conversation engine
  on Windows.

### Added
- **Backups tell you when they are waiting.** If a backup attempt is held
  or fails - for example your Vault was just restored and wants its export
  imported first - the Flowsta Account section says so in plain words,
  with what to do next. Silence no longer looks like success.
- **Key recovery reads as one story.** When your Vault holds a different
  conversation key than this device, Backups & recovery walks you through
  it as two labeled steps: restore the key, then restore the
  conversations.

## [0.1.0] - 2026-07-29

The first stable release of Your Own AI - private AI on your machine.
No one in control but you.

- **Yours, offline.** Author AIs with their own personalities, portraits,
  memories, and knowledge. Chat with open models from the built-in
  catalog, GPU accelerated, with no account and nothing leaving your
  device.
- **Documents, with proof.** Attach files - scanned paper included, read
  on-device - and check any answer claim by claim against the exact
  wording in the source.
- **Projects.** Open a folder and your AI reads files, proposes edits,
  and runs commands, asking permission for every action - powered by the
  free Your Own AI Build add-on.
- **Memory you can read.** A shared profile, per-AI memories, and project
  memory - every entry visible, editable, and deletable.
- **Records you can prove.** Conversations are written into
  tamper-evident, signed records on your device. Export any
  conversation, and optionally sign it with your Flowsta identity.
- **Backed up, recoverable.** With Flowsta Vault connected, every
  conversation, AI, and memory backs up automatically and restores on a
  new device.
- **Share your AIs.** Export any AI as a signed pack others can import
  and verify - eight free characters are on yourownai.net.
- **Online when you want it.** Optional paid plans add frontier models
  and web search through a relay that strips your identity and never
  stores your messages. Everything local stays free, always.
- **An engine for other apps.** A local OpenAI-compatible endpoint
  serves your AIs - personality, memory, and records included - to
  editors, agent frameworks, and scripts, on this computer or your
  network.
- Installers are code signed on Windows and signed and notarized on
  macOS.

## [0.1.0-rc.2] - 2026-07-29

### Fixed
- The projects dropdown in the header no longer gets painted over by
  the AI selector row on the chat page - header menus now always stack
  above page content.

## [0.1.0-rc.1] - 2026-07-29

### Added
- The "How to connect" panel in External access links to step-by-step
  guides for Hermes Agent, OpenClaw, and other OpenAI-compatible apps
  at docs.yourownai.net.

### Changed
- Windows installers are now code signed - no more "Windows protected
  your PC" step during install. macOS builds remain signed and
  notarized as always.

## [0.1.0-beta.16] - 2026-07-29

### Added
- **Serve your AIs to your other devices.** A new toggle in Settings →
  External access opens the local endpoint to your network, minting an
  access key that other devices present as their API key - the same
  three-field setup every OpenAI-compatible app already uses, with Copy
  setup providing all three. Apps on this computer stay keyless, devices
  without the key are refused, and the key can be regenerated anytime.

## [0.1.0-beta.15] - 2026-07-28

### Added
- A "Reading ..." notice appears the moment any file is attached, so a
  large document never looks like nothing happened while it's read in.

### Changed
- The signed-export dialogs (Export AI and knowledge packs) now know
  whether Flowsta Vault is installed and unlocked, and guide you to the
  right next step for each case - including a direct link to get the
  Vault when it isn't installed. Exporting unsigned is always available.

## [0.1.0-beta.14] - 2026-07-27

### Fixed
- The monthly-allowance and sign-in notices now appear as proper cards in
  normal chat as well - the last remaining path that printed the raw error
  into the reply.

## [0.1.0-beta.13] - 2026-07-27

### Fixed
- Online-model billing and sign-in notices now appear as proper cards on
  every failure path during project work - one route was still printing
  the raw error into the chat.

## [0.1.0-beta.12] - 2026-07-27

### Changed
- The loaded-model indicator now sits first in the header, so the project
  chip and conversations stay together.

### Fixed
- Sign-in and plan notices now appear as proper cards during project work
  too - an online model needing attention mid-session no longer prints raw
  error text into the chat. Sending a new message clears the previous
  notice.

## [0.1.0-beta.11] - 2026-07-27

### Changed
- **A new app icon.** The mark in neutral chrome on a black tile, sized to
  be seen.
- **Conversation backups that grow with you.** With the newest Flowsta
  Vault, each conversation backs up as its own compressed object - there
  is no overall size budget, a single long session can never be too large
  to protect, and backup runs only re-send conversations with new
  messages. Older Vaults keep the single-snapshot backup they have today.
- The NVIDIA graphics-card speed tip now sits below the message field on
  the home page.
- Backups copy in Settings now describes the one recovery story: your
  key and conversations back up to your Flowsta Vault together.

## [0.1.0-beta.10] - 2026-07-27

### Added
- **Projects: agentic coding in chat.** Open a project folder and your AI
  works in it - reads files, makes edits, and runs commands, always with
  your permission. Every step is recorded in your private transcripts.
  Projects need Your Own AI Build, a free add-on downloaded with one
  click from inside the app (the project menu or the Components page).
- **See the work as it happens.** A working turn shows its whole story
  live: each step with a readable label and its real result, the model's
  thinking, file edits as colored diffs, and long-running commands
  streaming their output - full scrollback while they run, following the
  newest line until you scroll up. When the turn ends it folds into a
  single summary line you can reopen any time. A "Simple project view"
  setting trims the verbosity, never the liveness.
- **Project memory.** Each project keeps a memory all your AIs share:
  an AI can deliberately save a note while it works (you see exactly
  what it wants to save before allowing it), each session's takeaways
  are distilled when you finish, and you can edit every line yourself.
  Remember something "for this project" or "for this AI" - your choice.
- **Conversations pick up where they left off.** Reopening a project
  conversation restores what the AI knew, so it remembers the plans and
  commands from earlier instead of starting blank.
- **Cost-aware routing for projects.** Side tasks run on your device when
  your hardware is comfortably up to it, and a thrifty setting keeps
  whole project sessions on-device when they fit. The routing settings
  explain exactly what happens and when.

### Fixed
- A reply could occasionally go missing from your records when two
  saves landed at the same moment. Saving is now serialized per
  identity and retried, and long results are trimmed to fit instead of
  failing silently.

## [0.1.0-beta.9] - 2026-07-17

### Added
- **Live web-search progress.** While an online search model researches,
  the status line shows each step - "Searching the web (3)..." and the
  actual queries it ran - instead of a silent wait. Deep research turns
  used to look frozen for 30-60 seconds while working perfectly.

### Changed
- **Online questions start much sooner.** The pre-checks that decide how a
  message is handled now run alongside routing instead of before it, and
  they no longer wait behind a model that's still loading. The worst case
  - an online question right after launch - used to stall for many
  seconds before anything happened.
- **Honest status lines.** The model-loading indicator only appears when
  your question is actually waiting on a model load, and it names the
  model. A background warm-up no longer badges an unrelated reply with a
  bare loading icon.
- **Thinking text reads properly.** The thinking box and the Thoughts
  view both render formatting the same way - no more doubled paragraph
  gaps in one and raw markdown in the other - and headings inside
  reasoning render small instead of shouting.
- Questions about upcoming fixtures and betting odds now count as
  needing current information and go to the web.

### Fixed
- A search model's reasoning could print a stray sentence (or more) into
  the reply when it kept thinking between searches. Reasoning now always
  lands in the thinking box. (Server-side - this also repairs older
  betas.)

## [0.1.0-beta.8] - 2026-07-17

### Fixed
- **Everyday questions no longer route to your medical model.** Health
  detection is now measured and precise: a question must genuinely read as
  being about your health, not merely resemble one. Previously questions
  like "whats the latest news" could be kept off the web and answered by
  the medical model.
- **A medical model can't take over general chat.** Specialist models only
  answer the questions they're for; once a health turn is done, the next
  ordinary question switches back to your general model instead of
  sticking with the specialist.
- **MedGemma's reasoning now shows in the thinking box** instead of
  printing inside the reply (which used to start with a stray "thought").
- **Hard questions sent online answer again.** The online service rejected
  a request setting used with the newest models; fixed on our servers, so
  this also repairs older betas.

### Added
- **Colors and gradients in the thumbnail gallery** - ten solid colors and
  ten soft radial gradients for a clean, professional look. The gallery is
  now grouped as Colors, Gradients, People, and Characters (the default
  AIs' portraits live in People and Characters now, not a separate group).

## [0.1.0-beta.7] - 2026-07-17

### Added
- **Kimi models join the online catalog.** Kimi K3 - Moonshot AI's new
  flagship with deep reasoning, a huge context window, and image
  understanding - plus the remarkably low-cost Kimi K2.6 and the dedicated
  Kimi K2.7 Code.
- **A better Online Models page.** Now matches the Offline Models layout:
  filter tabs (All, Chat, Web search, Coding) with model counts over a
  single grid, and a sort control - newest, name, or price. Each card shows
  which categories the model belongs to, and an "Auto pick" badge marks the
  models automatic routing already uses on your behalf.

### Changed
- A model can now appear in more than one category - Kimi K3 and GPT-5.6
  Sol show under both Chat and Coding, where they belong.

## [0.1.0-beta.6] - 2026-07-17

### Added
- **Medical models.** MedGemma 4B and 27B - Google's health-tuned models,
  both able to read images - join the model catalog, with a GPT-OSS 120B
  variant for high-memory machines. Medical models download after a short
  agree-to-the-publisher's-terms step, shown right in the download flow.
- **Health questions stay on your device.** In the online-and-offline Auto
  mode, a question about your health never auto-routes to an online model:
  it stays local and prefers your medical model if you have one - photos of
  skin, X-rays, and scans included. The "Model" note under the reply tells
  you when this happened.
- **"Remember this" everywhere.** Save any reply, highlighted passage, or
  transcript entry into memory: a Remember button under each reply, a
  floating chip when you highlight text in a reply, and a button under each
  entry on the memory page.
- **Remember is reversible, and you choose where saves go.** Every Remember
  button is a toggle - click "Remembered" to forget it again, even after a
  restart. A new Settings - Memory section picks the destination for each
  kind of save (kept to that AI only, or shared notes every AI can draw on)
  and gathers the automatic-learning switch.

### Fixed
- Downloading a vision model now says what's happening when it fetches the
  second file (the small projector that lets the model read images) instead
  of showing a second unlabeled progress bar.
- Image questions no longer stall when the preferred vision model is too
  large for your hardware - they fall back to an image-capable model that
  fits.
- Dropdowns opened near the bottom of the edit-AI dialog now scroll into
  view instead of being clipped.

## [0.1.0-beta.5] - 2026-07-16

### Changed
- **Your first model no longer gets pinned to your AIs.** On a fresh install,
  AIs are set to "Auto - Offline Only", so they automatically use the best
  model you have as your collection grows, instead of staying on the starter
  model forever.
- **Smoother, lighter streaming.** Replies render with far less overhead
  while generating - most noticeable on long reports with fast graphics
  cards - and switching models mid-conversation starts the reply about half
  a second sooner.

## [0.1.0-beta.4] - 2026-07-16

### Added
- **Give your AIs documents.** Editing an AI now has a Knowledge tab: add
  files (PDF, Word, Excel, text, code) and the AI reads and remembers them,
  drawing on the relevant parts in any conversation. Original files can be
  moved or deleted afterward - the AI keeps its own copy. A large document
  costs nothing extra per message: only the pieces that matter are used.
  Documents also show on the AI's memory page, where they can be added too.
- **A cleaner edit-AI dialog.** Editing an AI now uses a wider layout with
  sections - Basics, Behaviour, Details, Knowledge, Appearance - instead of
  one long scroll. Creating a new AI stays quick and simple.
- **The NVIDIA engine is offered on the home screen.** If your graphics card
  qualifies and the high-performance engine isn't installed, a dismissible
  tip lets you download it right there - no trip to Settings.

### Changed
- **Attached files now show as chips in the message box** - name, size, and
  a remove button - instead of a list below it. Images appear as thumbnails
  in the same row. A context-usage note appears only when attachments start
  to crowd the model's memory.

## [0.1.0-beta.3] - 2026-07-16

The inference engine now runs on clean Windows and macOS machines - beta 2's
"model couldn't be loaded" errors were the engine failing to start at all.

### Fixed
- **Windows: the engine no longer needs Microsoft's C++ runtime installed.**
  On machines with an older Visual C++ redistributable the engine crashed
  instantly and the app misread it as "model too large". The runtime is now
  built into the engine itself, so nothing on the machine matters.
- **macOS: the engine no longer depends on Homebrew.** It was linked against
  a Homebrew OpenSSL library that only exists on build machines, so it died
  on launch on real Macs. It now has no such dependency.
- **Honest errors when a model fails to load.** "Too large for your graphics
  card" is now only shown when the engine actually ran out of memory; an
  engine crash says so instead of sending you hunting for smaller models.

### Changed
- **New app icon.** The mark now sits on a dark gradient tile so it reads
  clearly on any desktop, light or dark, at every size.

## [0.1.0-beta.2] - 2026-07-16

Fixes from the first day of beta testing on Windows and low-memory Macs.

### Fixed
- **Windows: the app can actually run models now.** The bundled inference
  engine linked two OpenSSL libraries that aren't present on a normal
  Windows machine, so it crashed on launch with missing-DLL errors. The
  engine is rebuilt with no OpenSSL dependency, and the build now fails if
  that dependency ever sneaks back in.
- **Windows: no more stray terminal windows.** The background services the
  app starts (key store, conversation store, inference engine) had visible
  console windows; they are now hidden automatically.
- **Windows: closing and reopening the app works.** Background services are
  now tied to the app's lifetime, so quitting can't leave orphans behind
  that block the next launch from recording conversations.
- **Small-memory machines get honest model recommendations.** On an 8GB
  MacBook Air the welcome screen recommended a 16.8GB model and the models
  page showed nothing as runnable. Apple Silicon's shared memory is now
  detected as the GPU budget, the memory reserve scales with machine size,
  and the first-run recommendation uses the same fit math as the models
  page.

### Changed
- Beta builds are not Windows code-signed (SmartScreen will ask once);
  release candidates and stable releases are signed as usual.

## [0.1.0-beta.1] - 2026-07-15

First public beta.

### Highlights
- Chat with AI models running entirely on your machine - a curated catalog of
  open models sized from 2B to 32B, with hardware-aware recommendations so you
  only see what your computer can actually run.
- Auto model routing: let the app pick the best model per question, offline
  only or a mix of offline and online, with your choices for which online
  model handles current-info and hard questions.
- Online models (with a plan): the GPT-5.6 family, Grok 4.5, Grok Build, and
  Sonar - including live web search with cited sources.
- Every reply shows which model answered and why (the Model button under each
  answer), and can be redone on your device or online with one click.
- Persistent memory: your AIs remember facts you teach them and past
  conversations, stored encrypted on your machine.
- Attachments and vision: images, documents, and OCR for scanned PDFs.
- Conversation history is kept as an append-only encrypted transcript, with
  signed Markdown export.
- GPU acceleration out of the box (Vulkan on Linux and Windows, Metal on
  macOS), an optional high-performance CUDA engine download for NVIDIA cards,
  and the option to connect your own inference server.
- Back up and restore everything through your Flowsta Vault.

### Known beta limitations
- No auto-update yet: install new betas manually.
- Windows CUDA engine is built but not yet verified on hardware.
