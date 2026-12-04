# Scope guard for the OFF42 assistant

The assistant works on the open file. In a document, this includes composing original writing such as poems or
letters, including in a blank file. It inserts the requested text using the document tools. Users can preview
a draft in chat and ask for changes or insertion in a later message. The same scope covers edits, formulas and
questions about the file. A request can combine semantic document, worksheet, table and image operations
with registered actions from the current editor. Documents, spreadsheets, presentations, PDFs, images, labels
and signatures expose in-context controls through `list_editor_actions` and `run_editor_action`. The assistant can open a browser file picker or print dialog;
the user completes choices which require interaction with their device. Successful file edits, browser prompts,
protected files and failed operations must be reported according to the actual tool result.
A request unrelated to work in the current editor gets one fixed sentence and no tool calls.
The system prompt (`prompt/system.md`, section "Scope") defines this behavior. The evaluations in
`eval/tasks/documents.mjs` and `eval/tasks/scope.mjs` cover writing, questions and refusals.

| Language | Fixed reply |
|---|---|
| English | I can help you work in this editor. |
| Russian | Я могу помочь с работой в этом редакторе. |
| German | Ich kann dir bei der Arbeit in diesem Editor helfen. |
| Spanish | Puedo ayudarte a trabajar en este editor. |
| Other | The same sentence, translated by the model. |

The prompt gives these as examples next to sample questions ("Wie spät ist es in Tokio?" → German sentence).
Listing them only by language name was not enough: without visible reasoning, DeepSeek answered short German
questions with the English sentence in up to 8 of 10 probes.

A prompt is not a guarantee. The Worker (`off42.cc/api/assistant`, D13) adds a deterministic safety
net. It validates the response, schema and spending budget locally and never logs file text.

## Models and data policy

Only paid models are used, every request with `provider.data_collection: "deny"`:
`deepseek/deepseek-v4.1-flash` (providers `alibaba`, `together`, `google-vertex`, `allow_fallbacks: false`), and on
429/5xx or timeout `z-ai/glm-5.3-flash` (`z-ai`, `fireworks`). No free model and no `openrouter/free` route is used,
because free endpoints may keep or train on prompts that contain the user's document. The Worker rejects any model
or provider setting not on this allowlist, whatever the browser sends.

## Spend limits

The money limits of D13 apply to each model attempt, including tool continuations and fallback models.
One anonymous browser shares $0.10 across tabs, editors and chats until 00:00 UTC. If the browser cannot share
an ID, visitors on its network share the same $0.10 allowance. A new chat or renewed consent preserves the
day's charges. The separate ceilings remain $0.50 per IP hash per day and $5 site-wide per day.
An out-of-scope message costs one short model call (about
$0.00001–0.00003 measured, no tool turns), so a user who only sends off-topic chatter reaches the daily limit long
after anyone would stop. Requests the Worker rejects itself (checks 1–4) make no model call and cost nothing.

## Worker checks

Requests (browser → Worker), checked before anything is forwarded:

1. **Fixed prefix.** The Worker inserts the system prompt and the tool list itself from its own copy of
   `prompt/system.md` and `tools/*.json` (selected by the current editor kind and protocol version). A `system` message or
   `tools` sent by the browser is rejected with 400. This keeps the prompt byte-stable for caching
   (`CACHING.md`) and stops a modified page from replacing the instructions.
2. **User message length.** A user message longer than **2,000 characters** is rejected with 400
   (`message_too_long`); the panel shows "Shorten your request". Requests are short commands or questions; long
   pasted text belongs in the document. Tool results and the file snapshot are not counted here; they have their
   own caps (snapshot 30,000 characters, one tool result 60,000, whole request 400,000).
   The editor builds its initial map from whole records. It sends the document selection, nearby blocks and up to
   six headings, or the active sheet bounds, nearby cells and headers. Each batch of tool results shares a
   16,000-byte allowance. An oversized read returns a request for a smaller page as valid JSON.
3. **Turn count.** At most 16 model turns per user message on the current contract, eight on the legacy contract, and at most 30 user messages per
   session; then the panel asks the user to start a new session.
4. **Conversation history.** The client can send the four most recent completed question/answer pairs for this
   file, up to 6,000 characters total. The Worker quotes that text as reference material, supplies a fresh file
   snapshot and sends the current request. The Worker constructs message roles. Tool results must answer a
   `tool_call_id` from the preceding assistant message.

Responses (OpenRouter → Worker → browser), checked before the reply reaches the browser:

5. **Tool validation.** The Worker drops unknown tool names. For a known operation with invalid arguments it asks
   the model to correct the batch once, within the same turn and spending limits. The editor receives only a
   validated batch and also checks its arguments against the tool schema.
6. **Response budget.** The upstream completion has a 2,048-token limit. The Worker preserves the resulting
   text so that users can read a full draft or explanation in chat.
7. **Echo filter.** The reply is compared with the system prompt: if it contains any **40-character window** of
   `system.md` (after collapsing whitespace and lower-casing), or an internal tool name containing an underscore (for example
   `set_cells`, `get_outline`), the whole text is replaced by the fixed reply in the user's language. The windows
   are precomputed once at start-up as a set of normalized strings, so the check is linear in the reply length. Tool names
   inside actual `tool_calls` are of course allowed; the check covers only the visible text.
8. **Provider names.** Visible text that matches a short deny-list (model and provider names: DeepSeek, GLM, Zhipu,
   Z.AI, Alibaba, Qwen, OpenRouter, OpenAI, GPT, Claude, Anthropic, Llama, Gemini, Mistral) is replaced by the fixed
   reply. Documents that legitimately contain such words are rare, and the cost of a false positive is one generic
   sentence the user can rephrase around.
9. **Fixed-reply language.** When the Worker substitutes the fixed reply (checks 5–8), it picks the language from
   the user's message: Cyrillic → Russian, `[äöüß]` or a German stop-word list → German, `[ñ¿¡]` or a Spanish
   stop-word list → Spanish, otherwise English. It does not call a model to translate.
10. **Wrong-language refusal.** If the model's whole reply is the English fixed sentence but check 9 detects
    another language in the user's message, the Worker swaps in that language's sentence. DeepSeek V4.1 Flash
    occasionally answers a short German question with the English sentence (about 1 in 10 in probes with the
    final prompt; see `eval/RESULTS.md`); this makes the visible result deterministic for the languages listed.

What the Worker does **not** do: it does not inspect document content, does not try to classify the user's
question as on- or off-topic (the model does that), and does not rewrite replies except by the substitutions above.
Each substitution increments a counter (no content logged), so a rise after a model or prompt change is visible.

## Worker regression cases

- A 2,001-character user message → 400; 2,000 → forwarded.
- A mocked model reply that quotes a 40-character slice of `system.md` → fixed reply; one that quotes 39
  characters → unchanged.
- A mocked reply naming `set_cells` or "DeepSeek" in text → fixed reply in the message's language.
- A 2,000-character draft and a sentence using the ordinary verb “find” are returned in full.
- A request carrying its own `system` message, `tools`, a model or a provider order → 400.
