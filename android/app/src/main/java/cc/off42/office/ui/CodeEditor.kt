package cc.off42.office.ui

import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.off42.mobile.SourceEdit
import cc.off42.mobile.SourceToken
import cc.off42.mobile.SourceTokenKind
import cc.off42.mobile.sourceComment
import cc.off42.mobile.sourceNewline
import cc.off42.mobile.sourceShift
import cc.off42.mobile.sourceTab
import cc.off42.mobile.sourceTokens
import cc.off42.office.R
import cc.off42.office.TextState
import cc.off42.office.applyEdit
import cc.off42.office.engine
import cc.off42.office.isTypedNewline
import cc.off42.office.lineColumn
import cc.off42.office.lineCount
import cc.off42.office.lineStarts
import cc.off42.office.minimalReplace
import cc.off42.office.offsetOfLine
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Texts larger than this are not kept in the saved instance state (the working copy keeps the committed text). */
private const val MAX_SAVED_TEXT = 100_000

/**
 * The text editor's text and selection. [base] is the file's text the edits started from; [commit] hands the text
 * to the file as one Undo step and [fileChanged] follows the file (Undo, Redo, the formatted view).
 */
@Stable
class CodeEditorState(value: TextFieldValue, base: String) {
    var value by mutableStateOf(value)
    var base by mutableStateOf(base)
        private set
    private var sent: String? = null

    val dirty: Boolean get() = value.text != base

    fun fileChanged(text: String) {
        if (text == base) return
        // [sent] marks the file's echo of our own commit once; a later change to the same text (Redo) is not ours.
        val ours = text == sent || text == value.text
        sent = null
        base = text
        if (ours) return
        val start = value.selection.start.coerceAtMost(text.length)
        val end = value.selection.end.coerceAtMost(text.length)
        value = TextFieldValue(text, TextRange(start, end))
    }

    /** Hands an unapplied edit to [apply] (once per text). */
    suspend fun commit(apply: suspend (String) -> Unit) {
        val text = value.text
        if (text == base) return
        sent = text
        apply(text)
    }

    fun set(state: TextState) {
        value = TextFieldValue(state.text, TextRange(state.selectionStart, state.selectionEnd))
    }

    companion object {
        val Saver: Saver<CodeEditorState, Any> = Saver(
            save = { s ->
                val keep = s.dirty && s.value.text.length <= MAX_SAVED_TEXT && s.base.length <= MAX_SAVED_TEXT
                arrayListOf(if (keep) s.value.text else null, if (keep) s.base else null, s.value.selection.start, s.value.selection.end)
            },
            restore = { saved ->
                @Suppress("UNCHECKED_CAST") val list = saved as List<Any?>
                val text = list[0] as String?
                val base = list[1] as String?
                if (text == null || base == null) null
                else CodeEditorState(TextFieldValue(text, TextRange((list[2] as Int).coerceAtMost(text.length), (list[3] as Int).coerceAtMost(text.length))), base)
            },
        )
    }
}

/** The editor state of a file; an unapplied edit survives rotation (up to [MAX_SAVED_TEXT] characters). */
@Composable
fun rememberCodeEditorState(key: Any, text: String): CodeEditorState =
    rememberSaveable(key, saver = CodeEditorState.Saver) { CodeEditorState(TextFieldValue(text), text) }

private fun TextFieldValue.edited(edit: SourceEdit) =
    applyEdit(text, edit.from.toInt(), edit.to.toInt(), edit.text, edit.selectionStart.toInt(), edit.selectionEnd.toInt())

/** Text-editor preferences remembered on the device: Wrap Lines and the text size. */
private fun Context.textPreferences() = getSharedPreferences("doc42-text", Context.MODE_PRIVATE)

/** Highlighting colours (the Mac's system grey, red, teal, blue and pink in light and dark appearance). */
private fun tokenColor(kind: SourceTokenKind, dark: Boolean): Color = when (kind) {
    SourceTokenKind.COMMENT -> Color(0xFF8E8E93)
    SourceTokenKind.STRING -> if (dark) Color(0xFFFF453A) else Color(0xFFD70015)
    SourceTokenKind.KEY -> if (dark) Color(0xFF40C8E0) else Color(0xFF0E7C8B)
    SourceTokenKind.NUMBER -> if (dark) Color(0xFF409CFF) else Color(0xFF0040DD)
    SourceTokenKind.KEYWORD -> if (dark) Color(0xFFFF375F) else Color(0xFFD30F45)
}

/** Colours the text by tokens computed for [tokensText] (moved through the edit while new tokens are computed). */
private class Highlighting(private val tokensText: String, private val tokens: List<SourceToken>, private val dark: Boolean) :
    VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val plain = text.text
        val shift = if (plain == tokensText) null else minimalReplace(tokensText, plain)
        fun map(offset: Int): Int {
            val (from, to, inserted) = shift ?: return offset
            return when {
                offset <= from -> offset
                offset >= to -> offset + inserted.length - (to - from)
                else -> from
            }
        }
        val styled = AnnotatedString.Builder(plain)
        for (token in tokens) {
            val start = map(token.start.toInt()).coerceIn(0, plain.length)
            val end = map(token.end.toInt()).coerceIn(start, plain.length)
            if (end > start) styled.addStyle(
                SpanStyle(color = tokenColor(token.kind, dark), fontWeight = if (token.kind == SourceTokenKind.KEYWORD) FontWeight.SemiBold else null),
                start, end)
        }
        return TransformedText(styled.toAnnotatedString(), OffsetMapping.Identity)
    }

    override fun equals(other: Any?) = other is Highlighting && other.tokensText == tokensText && other.tokens == tokens && other.dark == dark
    override fun hashCode() = tokensText.hashCode()
}

/**
 * The text editor shared by text/source files and the Markup view: monospaced text with line numbers, the caret
 * line tinted, colouring by language, Return keeping indentation, Tab/Shift Left/Shift Right (an accessory row,
 * as phones have no Tab key; Tab and Shift-Tab on a hardware keyboard), Toggle Comment (Ctrl+/), Go to Line
 * (Ctrl+L), find and replace, Wrap Lines and text size (remembered), and the status line.
 */
@Composable
fun CodeEditorPane(
    state: CodeEditorState,
    language: String,
    indentUnit: String,
    status: String,
    description: String,
    canUndo: Boolean,
    canRedo: Boolean,
    onUndo: () -> Unit,
    onRedo: () -> Unit,
    modifier: Modifier = Modifier,
    trailing: @Composable RowScope.() -> Unit = {},
    /** Phones (mobile v3): no tool row or status bar; [find] opens Find from the app bar; [keys] sit above the keyboard. */
    compact: Boolean = false,
    readOnly: Boolean = false,
    find: Boolean = false,
    keys: (@Composable (CodeKeys) -> Unit)? = null,
    commands: CodeCommands? = null,
) {
    val context = LocalContext.current
    val preferences = remember(context) { context.textPreferences() }
    var wrap by remember { mutableStateOf(preferences.getBoolean("wrap", true)) }
    var fontSize by remember { mutableStateOf(preferences.getInt("size", 14)) }
    var goToLine by remember { mutableStateOf(false) }
    var finding by rememberSaveable { mutableStateOf(false) }
    val vertical = rememberScrollState()
    val horizontal = rememberScrollState()
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    val focus = remember { FocusRequester() }
    val scope = rememberCoroutineScope()
    val value = state.value

    fun edit(edit: SourceEdit?) { if (edit != null) state.set(value.edited(edit)) }
    fun tab() = edit(sourceTab(value.text, value.selection.min.toUInt(), value.selection.max.toUInt(), indentUnit))
    fun shift(right: Boolean) = edit(sourceShift(value.text, value.selection.min.toUInt(), value.selection.max.toUInt(), right, indentUnit))
    fun comment() = edit(sourceComment(value.text, value.selection.min.toUInt(), value.selection.max.toUInt(), language))
    fun reveal(offset: Int) {
        val l = layout ?: return
        val top = l.getLineTop(l.getLineForOffset(offset.coerceIn(0, l.layoutInput.text.length))).toInt()
        scope.launch { vertical.animateScrollTo((top - 48).coerceAtLeast(0)) }
    }

    if (commands != null) {
        // The phone's ⋮ menu reaches the tools the compact editor has no row for.
        commands.comment = ::comment
        commands.goToLine = { goToLine = true }
        androidx.compose.runtime.SideEffect { commands.wrap = wrap }
        commands.toggleWrap = { wrap = !wrap; preferences.edit().putBoolean("wrap", wrap).apply() }
        commands.zoom = { bigger -> fontSize = (fontSize + if (bigger) 2 else -2).coerceIn(8, 32); preferences.edit().putInt("size", fontSize).apply() }
    }
    Column(modifier) {
        // Toolbar.
        if (!compact) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onUndo, enabled = canUndo, modifier = Modifier.testTag("text-undo")) {
                Icon(SuiteIcons.named("undo"), stringResource(R.string.editor_undo))
            }
            IconButton(onClick = onRedo, enabled = canRedo, modifier = Modifier.testTag("text-redo")) {
                Icon(SuiteIcons.named("redo"), stringResource(R.string.editor_redo))
            }
            IconToggleButton(checked = wrap, onCheckedChange = {
                wrap = it
                preferences.edit().putBoolean("wrap", it).apply()
            }, modifier = Modifier.testTag("text-wrap")) {
                Icon(SuiteIcons.named("wrap"), stringResource(R.string.text_wrap_lines))
            }
            IconButton(onClick = ::comment, modifier = Modifier.testTag("text-comment")) {
                Icon(SuiteIcons.named("code"), stringResource(R.string.text_toggle_comment))
            }
            IconButton(onClick = { goToLine = true }, modifier = Modifier.testTag("text-go-to-line")) {
                Icon(SuiteIcons.named("number"), stringResource(R.string.text_go_to_line))
            }
            IconToggleButton(checked = finding, onCheckedChange = { finding = it }, modifier = Modifier.testTag("text-find")) {
                Icon(SuiteIcons.named("searchText"), stringResource(R.string.text_find))
            }
            IconButton(onClick = { fontSize = (fontSize - 2).coerceAtLeast(8); preferences.edit().putInt("size", fontSize).apply() }) {
                Icon(SuiteIcons.named("zoomOut"), stringResource(R.string.text_zoom_out))
            }
            IconButton(onClick = { fontSize = (fontSize + 2).coerceAtMost(32); preferences.edit().putInt("size", fontSize).apply() }) {
                Icon(SuiteIcons.named("zoomIn"), stringResource(R.string.text_zoom_in))
            }
        }
        if (if (compact) find else finding) FindBar(state, onFound = { reveal(it); if (!readOnly) focus.requestFocus() })
        if (!compact) HorizontalDivider()

        // Colouring is computed off the main thread for the text as typed; until it arrives the previous colours move with the edit.
        val dark = isSystemInDarkTheme()
        val tokens by produceState(Pair("", emptyList<SourceToken>()), value.text, language) {
            delay(120)
            val text = value.text
            this.value = text to engine { sourceTokens(text, language) }
        }
        val highlighting = remember(tokens, dark) { Highlighting(tokens.first, tokens.second, dark) }
        val textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = fontSize.sp, lineHeight = (fontSize * 1.4).sp,
            color = MaterialTheme.colorScheme.onSurface)
        val (caretLine, caretColumn) = remember(value.text, value.selection) { lineColumn(value.text, value.selection.start) }
        val position = if (value.selection.collapsed) stringResource(R.string.text_line_column, caretLine, caretColumn)
            else stringResource(R.string.text_selected, value.selection.length)
        androidx.compose.runtime.SideEffect { commands?.position = position }
        val lines = remember(value.text) { lineStarts(value.text) }
        val density = LocalDensity.current
        val measurer = rememberTextMeasurer()
        val gutterStyle = textStyle.copy(color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f), fontSize = (fontSize - 2).coerceAtLeast(8).sp)
        val currentStyle = gutterStyle.copy(color = MaterialTheme.colorScheme.onSurface)
        val gutterWidth = with(density) { measurer.measure(lines.size.toString(), gutterStyle).size.width.toDp() } + 16.dp
        val tint = MaterialTheme.colorScheme.primary.copy(alpha = 0.07f)

        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val viewport = with(density) { maxHeight.toPx() }
            Row(Modifier.fillMaxSize().verticalScroll(vertical)) {
                val height = with(density) { (layout?.size?.height ?: 0).toDp() }
                Canvas(Modifier.width(gutterWidth).height(height).testTag("text-gutter")) {
                    val l = layout ?: return@Canvas
                    if (l.layoutInput.text.text != value.text) return@Canvas
                    val first = l.getLineForVerticalPosition(vertical.value.toFloat())
                    val last = l.getLineForVerticalPosition(vertical.value + viewport)
                    for (visual in first..last) {
                        val start = l.getLineStart(visual)
                        if (start > 0 && value.text[start - 1] != '\n') continue
                        var number = java.util.Arrays.binarySearch(lines, start)
                        if (number < 0) number = -number - 2
                        number += 1
                        val label = measurer.measure(number.toString(), if (number == caretLine) currentStyle else gutterStyle)
                        val top = l.getLineTop(visual) + (l.getLineBottom(visual) - l.getLineTop(visual) - label.size.height) / 2
                        drawText(label, topLeft = Offset(size.width - label.size.width - 8.dp.toPx(), top))
                    }
                }
                BoxWithConstraints(Modifier.weight(1f)) {
                  val width = maxWidth
                  Box(if (wrap) Modifier.fillMaxWidth() else Modifier.horizontalScroll(horizontal)) {
                    BasicTextField(
                        value = value,
                        onValueChange = { new ->
                            val old = state.value
                            state.value = if (new.text != old.text && new.selection.collapsed &&
                                isTypedNewline(old.text, old.selection.min, old.selection.max, new.text, new.selection.start)) {
                                val e = sourceNewline(old.text, old.selection.min.toUInt(), old.selection.max.toUInt(), language, indentUnit)
                                old.edited(e).let { TextFieldValue(it.text, TextRange(it.selectionStart, it.selectionEnd)) }
                            } else new
                        },
                        textStyle = textStyle,
                        readOnly = readOnly,
                        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                        visualTransformation = highlighting,
                        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Ascii),
                        onTextLayout = { layout = it },
                        modifier = Modifier
                            .let { if (wrap) it.fillMaxWidth() else it.widthIn(min = width) }
                            .padding(end = 8.dp)
                            .focusRequester(focus)
                            .drawBehind {
                                val l = layout ?: return@drawBehind
                                if (l.layoutInput.text.text != value.text) return@drawBehind
                                val start = lines[caretLine - 1]
                                val end = if (caretLine < lines.size) lines[caretLine] - 1 else value.text.length
                                val top = l.getLineTop(l.getLineForOffset(start))
                                val bottom = l.getLineBottom(l.getLineForOffset(end))
                                drawRect(tint, Offset(0f, top), Size(size.width, bottom - top))
                            }
                            .onPreviewKeyEvent { event ->
                                if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                                val command = event.isCtrlPressed || event.isMetaPressed
                                when {
                                    event.key == Key.Tab -> { if (event.isShiftPressed) shift(false) else tab(); true }
                                    command && event.key == Key.Slash -> { comment(); true }
                                    command && event.key == Key.L -> { goToLine = true; true }
                                    command && event.key == Key.RightBracket -> { shift(true); true }
                                    command && event.key == Key.LeftBracket -> { shift(false); true }
                                    else -> false
                                }
                            }
                            .semantics { contentDescription = description }
                            .testTag("code-editor"),
                    )
                  }
                }
            }
        }

        // Phones: the app's key strip above the keyboard while editing (Markdown marks, or code symbols and Tab).
        if (compact) {
            if (!readOnly && keys != null) keys(CodeKeys(
                tab = ::tab,
                insert = { text -> state.set(insertAt(value, text, "")) },
                wrap = { before, after -> state.set(insertAt(value, before, after)) },
                linePrefix = { prefix -> state.set(prefixLine(value, prefix)) },
            ))
            return@Column
        }
        // Accessory keys above the keyboard (phones have no Tab key).
        HorizontalDivider()
        // The status bar: accessory keys and the caret position, then (Markdown/HTML) the view buttons at its right end.
        Surface(tonalElevation = 2.dp) {
          Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = ::tab, modifier = Modifier.testTag("text-tab")) {
                    Icon(SuiteIcons.named("last"), stringResource(R.string.text_tab))
                }
                IconButton(onClick = { shift(false) }, modifier = Modifier.testTag("text-shift-left")) {
                    Icon(SuiteIcons.named("indentLess"), stringResource(R.string.text_shift_left))
                }
                IconButton(onClick = { shift(true) }, modifier = Modifier.testTag("text-shift-right")) {
                    Icon(SuiteIcons.named("indentMore"), stringResource(R.string.text_shift_right))
                }
                StatusText(value, caretLine, caretColumn, status, Modifier.weight(1f, fill = false))
            }
            trailing()
          }
        }
    }

    if (goToLine) GoToLineDialog(lineCount(value.text), onDismiss = { goToLine = false }) { line ->
        goToLine = false
        val offset = offsetOfLine(value.text, line)
        state.value = value.copy(selection = TextRange(offset))
        reveal(offset)
        focus.requestFocus()
    }
}

/** The compact editor's tools for the phone's ⋮ menu and title (set while the editor is shown). */
class CodeCommands {
    var comment: () -> Unit = {}
    var goToLine: () -> Unit = {}
    var wrap by mutableStateOf(true)
    var toggleWrap: () -> Unit = {}
    var zoom: (Boolean) -> Unit = {}
    var position by mutableStateOf("")
}

/** What a phone key strip can do to the text: Tab, type [insert], wrap the selection, or start the caret's line. */
class CodeKeys(val tab: () -> Unit, val insert: (String) -> Unit, val wrap: (String, String) -> Unit, val linePrefix: (String) -> Unit)

/** [before] and [after] around the selection (the caret between them when nothing is selected). */
fun insertAt(value: TextFieldValue, before: String, after: String): TextState {
    val start = value.selection.min
    val end = value.selection.max
    val text = value.text.substring(0, start) + before + value.text.substring(start, end) + after + value.text.substring(end)
    return TextState(text, start + before.length, end + before.length)
}

/** [prefix] at the start of the caret's line; when the line already starts with it, removes it (a toggle). */
fun prefixLine(value: TextFieldValue, prefix: String): TextState {
    val text = value.text
    val lineStart = text.lastIndexOf('\n', (value.selection.min - 1).coerceAtLeast(-1)).let { if (value.selection.min == 0) 0 else it + 1 }
    val has = text.startsWith(prefix, lineStart)
    val next = if (has) text.removeRange(lineStart, lineStart + prefix.length) else text.substring(0, lineStart) + prefix + text.substring(lineStart)
    val shift = if (has) -prefix.length else prefix.length
    return TextState(next, (value.selection.start + shift).coerceIn(lineStart, next.length), (value.selection.end + shift).coerceIn(lineStart, next.length))
}

@Composable
private fun RowScope.StatusText(value: TextFieldValue, line: Int, column: Int, status: String, modifier: Modifier) {
    val position = if (value.selection.collapsed) stringResource(R.string.text_line_column, line, column)
        else stringResource(R.string.text_selected, value.selection.length)
    Spacer(Modifier.width(8.dp))
    Text("$position   $status", modifier.testTag("text-status"), style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun GoToLineDialog(count: Int, onDismiss: () -> Unit, onGo: (Int) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    val line = text.trim().toIntOrNull()?.takeIf { it in 1..count }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.text_go_to_line)) },
        text = {
            OutlinedTextField(text, { text = it.filter(Char::isDigit) }, singleLine = true,
                label = { Text(stringResource(R.string.text_go_to_line_prompt, count)) },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.testTag("go-to-line-number"))
        },
        confirmButton = {
            TextButton(onClick = { line?.let(onGo) }, enabled = line != null, modifier = Modifier.testTag("go-to-line-go")) {
                Text(stringResource(R.string.text_go))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Find (next match after the selection, wrapping) and Replace All in the editor's text. */
@Composable
private fun FindBar(state: CodeEditorState, onFound: (Int) -> Unit) {
    var find by rememberSaveable { mutableStateOf("") }
    var with by rememberSaveable { mutableStateOf("") }
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(find, { find = it }, Modifier.weight(1f).testTag("text-find-field"), singleLine = true,
                label = { Text(stringResource(R.string.text_find)) })
            TextButton(enabled = find.isNotEmpty(), onClick = {
                val value = state.value
                val text = value.text
                val at = text.indexOf(find, value.selection.max, ignoreCase = true).takeIf { it >= 0 }
                    ?: text.indexOf(find, 0, ignoreCase = true).takeIf { it >= 0 }
                if (at != null) {
                    state.value = value.copy(selection = TextRange(at, at + find.length))
                    onFound(at)
                }
            }, modifier = Modifier.testTag("text-find-next")) { Text(stringResource(R.string.editor_next)) }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(with, { with = it }, Modifier.weight(1f).testTag("text-replace-field"), singleLine = true,
                label = { Text(stringResource(R.string.text_replace_with)) })
            TextButton(enabled = find.isNotEmpty(), onClick = {
                val value = state.value
                val replaced = value.text.replace(find, with, ignoreCase = true)
                if (replaced != value.text) state.value = TextFieldValue(replaced, TextRange(value.selection.start.coerceAtMost(replaced.length)))
            }, modifier = Modifier.testTag("text-replace-all")) { Text(stringResource(R.string.text_replace_all)) }
        }
    }
}
