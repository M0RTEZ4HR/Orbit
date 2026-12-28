# Orbit 1.4.0 for Windows

**Manual** is the default. No project or bot is linked on a clean installation. Open **Automation** at the top of the dashboard. The floating button stays where you drop it inside the monitor work area.

## Switching

- **Most quota left** compares the lowest remaining percentage across each eligible account's reported short and weekly limits. A tie follows list order from the current account.
- **Round robin** checks accounts after the current one, then wraps around. Unavailable accounts are skipped. Reorder accounts in their details.
- Orbit checks the Codex accounts about every two minutes when idle. Leave Orbit on the dashboard, hidden or in Automation. A switch requires a fresh zero reading, a matching active login, and an available destination with a future reset. Network errors and expired readings do not count as exhaustion. No eligible destination means waiting for another check.
- Save work first. Automatic changes may close and reopen Codex Desktop. An automatic change aborts if Desktop refuses a normal close. Manual **Switch & restart** still has its original force-close behavior. Pause rotation to keep your current account.
- Check your provider's terms and workspace restrictions. Only enable this for accounts you are authorized to use together.

<p align="center"><img src="images/switching-140.png" width="285" alt="Manual, most quota left and round robin switching options"></p>

## Chats

1. Open **Automation → Chats**. Orbit requests the current model catalog and up to 100 recent local conversations from the installed Codex CLI. **Active chats** filters the list to running, waiting and likely active conversations. A refresh starts automatically while the panel is open. To request an immediate update, press F5.
2. Choose a chat. This also links it to the private bot if you enable the bot. Only the linked chat number is used in Telegram. Choose **Unlink this chat** to remove it.
3. Compare the model and effort reported by Codex with **Orbit selection**. Each chat stores independent choices. A model change selects its default effort. Choose the chat settings again to clear your Orbit override. This leaves any previously saved Codex changes in place. Orbit reads the available levels from each model and checks them again at launch. **Persistent** is a reasoning level on models that offer it. Any future levels appear as the CLI reports them.
4. Leave the continuation message empty to resume unfinished work using the built-in instruction in your app language, or enter up to 1,024 characters on one line. Keep secrets out of this message.
5. **Continue in Orbit** starts a new turn in the selected chat. **Auto-continue** requests another turn after a verified automatic account switch only when the last turn failed or was interrupted. Only the selected chat can auto-continue. Manual continuation can also start a new turn on completed work.
6. **Stop Orbit turn** interrupts only Orbit’s own turn and pauses switching. It cannot stop another Desktop or terminal process or restore unsaved process memory.

<p align="center"><img src="images/reasoning-140.png" width="260" alt="Quick reasoning options"><img src="images/levels-140.png" width="260" alt="The model’s complete reasoning level list"></p>

### What happens when you select a level

Orbit saves your selection locally before asking Codex to apply it. The check mark shows the selection. The status above the controls shows the result.

| Status | Meaning |
| --- | --- |
| Applying in Codex | Orbit is waiting for a response. |
| Applied to remaining steps | The server that owns this turn accepted the update. A step already in progress keeps its existing settings. |
| Saved in Codex | Orbit updated an idle conversation and read the model and effort back from Codex without sending a message. |
| Saved for next Orbit turn | Orbit will request this setting the next time it continues the chat. This can happen with an isolated Desktop session, a busy writer or an unsupported change. |

The installed CLI controls which levels are offered. Persistent is a provider-defined option. It does not imply unlimited reasoning, unlimited quota or automatic continuation. Selecting a model also selects its default effort. Tap **Reasoning effort** to view the full catalog and the original level names.

Live changes use the experimental Codex `turn/settings/update` request. Orbit detects the CLI’s `step_model_switching` and `reasoning_effort_override` capabilities and enables supported flags for its own worker only. It can also use an existing local Codex control socket when the owning server supports the request. Orbit leaves global configuration, tool permissions, pending approvals and running processes alone when editing reasoning. For an idle chat Orbit uses `thread/settings/update` and checks the result. A live edit applies only to the current turn. The separate Orbit selection remains available for future Orbit turns.

**Reading activity.** For a conversation outside the current CLI process, Codex can return only saved settings. Orbit checks the latest turn of up to 16 recent unloaded conversations. A recent local task start with no matching end can produce **Likely active** when the CLI reports an incomplete interruption. This is an estimate. Other unavailable activity is marked unknown. The check uses local session event headers. No transcript is copied into Orbit’s settings or sent to Telegram.

This requires a CLI version with the [app-server protocol](https://developers.openai.com/codex/app-server/) methods used here. Orbit checks the reported project directory and model support before starting a turn. A project may expose conversation history and project files to the next account's service. Link only chats that can be shared with every eligible account. Orbit does not approve tool requests for you.

## Telegram

### Connect a private bot

1. In Telegram, open the official [@BotFather](https://t.me/BotFather), send `/newbot`, and follow the prompts to create a dedicated bot. Keep its token private. [Telegram’s bot setup guide](https://core.telegram.org/bots/tutorial#obtain-your-bot-token) explains how to obtain it.
2. Find your own numeric Telegram **user ID**. If you already have a Telegram Desktop export in JSON format, look for `personal_information.user_id` as described in the [Telegram export schema](https://core.telegram.org/import-export#personalinformation). Keep that export private. Your @username and the bot’s numeric ID will not work in this field.
3. In Orbit, open **Automation → Telegram**. Select **Telegram user ID**, enter your number and save it. Next, select **Bot token**, paste the token in the masked field and save. Enter credentials only inside the app. Avoid screenshots of this step.
4. Enable **Remote control** and wait for **Connected**. Open your private conversation with the new bot and send `/start`. Orbit ignores messages queued before it connected.
5. In **Automation → Chats**, select the conversations you want to control. Each linked conversation gets a number. Match this number in Orbit and Telegram before starting a turn. Only link projects that may be used with all accounts eligible for switching.

<p align="center">
<img src="images/telegram-140.png" width="260" alt="Two setup fields with remote control off">
<img src="images/chats-140.png" width="260" alt="Sample chat list in Orbit showing a linked slot number">
</p>

### Use the buttons

- Open **Linked chats** or **Active chats** and tap a chat number. Select **Models**, choose a model and tap a level under **Reasoning**. A check mark identifies your selection. Read the status to see how Codex handled it.
- Use **Back** for the previous screen or **Main menu** to start over. Orbit normally edits one message in place. If Telegram cannot edit it, the bot can send a replacement panel. Each keyboard works once and expires after 60 seconds. Send `/start` for a new menu.
- **Continue chat** starts a new turn with the saved local instruction. Review the selected chat and tap **Confirm**. **Stop Orbit turn** also pauses automatic switching. The buttons for starting, stopping and changing automatic behavior require confirmation.
- The menu follows Orbit’s language. When you change languages, send `/start` again. To disconnect, switch off **Remote control**. Use **Disconnect and forget bot** to remove the bot settings from Orbit.

### If something looks wrong

| Symptom | What to check |
| --- | --- |
| The bot does not reply | Keep Orbit running and confirm the numeric owner ID, token and private chat. A dedicated bot must have no active webhook or second polling client. |
| There are no chats | Select a conversation in Orbit first. The bot can list only locally linked chats. |
| A button expired | Send `/start` and use the latest menu. Check the Windows clock if buttons expire immediately. |
| A level is missing | Refresh the catalog and check the selected model. Availability can change after switching accounts. |
| A change is saved for later | The current turn may belong to another Desktop process. Orbit keeps the selection for its next turn. |
| The token was shared | Disable the bot, revoke the token in BotFather and replace it locally before reconnecting. |

### Command reference

Typed commands remain available for scripts. A valid typed action runs directly.

| Command | Effect |
| --- | --- |
| `/start`, `/menu`, `/help` | Open the button menu or the quick guide. |
| `/active`, `/refresh` | Filter active linked slots or update conversations, models and reasoning levels. |
| `/status` | Show rotation, selected slot, next model and effort, progress and last Codex percentages. |
| `/chats`, `/chat 1` | List locally linked slots or select a slot. Recheck numbering after unlinking. |
| `/models`, `/model 2` | Display the model catalog and select by number or model ID. |
| `/efforts`, `/levels`, `/effort high`, `/effort 3` | Show the supported levels and choose by name or number. |
| `/continue on`, `/continue off` | Toggle auto-continue. The older `/persistent on` and `/persistent off` aliases still work. For reasoning use `/effort persistent` on a compatible model. |
| `/auto off`, `/pause`, `/auto on` | Pause or re-enable a locally selected rotation mode. |
| `/resume`, `/stop` | Request a fresh turn with the saved message, or interrupt Orbit's turn and pause rotation. |
| `/run 1 2 high` | Select linked chat 1, model 2 and its high level, then request a turn using the saved message. Check the current indices and levels first. |

The bot accepts a limited command language. It cannot run arbitrary shell commands or accept free-form prompts. Telegram receives commands, numeric slots, model and effort settings, progress, status and quota percentages. Orbit does not include project names, paths, account names, email addresses, transcripts, prompt text or login credentials in status reports. These reports are still private. Protect your Telegram account and revoke the bot token in BotFather if it is exposed. Use **Disconnect and forget bot** to clear Orbit's stored bot settings.
