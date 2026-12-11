package cc.off42.office.ui

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import cc.off42.mobile.CellFormat
import cc.off42.mobile.spreadsheetCellFormat
import cc.off42.mobile.spreadsheetSetFormat
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import cc.off42.office.engine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Number format kinds offered in the cell settings, with the code each one writes (decimals etc. are applied by the engine). */
enum class NumberKind(val label: Int, val code: String) {
    AUTOMATIC(R.string.fmt_automatic, "General"),
    NUMBER(R.string.fmt_number, "0"),
    CURRENCY(R.string.fmt_currency, ""),
    PERCENT(R.string.fmt_percent, "0%"),
    DATE(R.string.fmt_date, "yyyy-mm-dd"),
    TIME(R.string.fmt_time, "hh:mm"),
    SCIENTIFIC(R.string.fmt_scientific, "0.00E+00"),
    TEXT(R.string.fmt_text, "@");

    companion object {
        /** The kind of a number format code (outside quoted text and brackets). */
        fun of(code: String): NumberKind {
            val plain = code.substringBefore(';').replace(Regex("\"[^\"]*\"|\\[[^]]*]|\\\\."), "").lowercase()
            return when {
                code.isBlank() || code.equals("general", ignoreCase = true) -> AUTOMATIC
                plain.contains('@') -> TEXT
                plain.contains('e') && plain.contains('0') && Regex("e[+-]").containsMatchIn(plain) -> SCIENTIFIC
                plain.contains('%') -> PERCENT
                plain.contains('y') || plain.contains('d') -> DATE
                plain.contains('h') || plain.contains('s') -> TIME
                code.contains('"') || code.contains("[$") || plain.any { it in "$€£¥₽₺₩₹" } -> CURRENCY
                else -> NUMBER
            }
        }

        /** A currency code for the device's currency: the symbol after the amount, as most locales write it. */
        fun currencyCode(locale: java.util.Locale = java.util.Locale.getDefault()): String {
            val symbol = runCatching { java.util.Currency.getInstance(locale).getSymbol(locale) }.getOrDefault("$")
                .replace("\"", "")
            return if (symbol == "$" || symbol == "£" || symbol == "¥") "\"$symbol\"#,##0.00" else "#,##0.00 \"$symbol\""
        }
    }
}

/** Fill colours offered for cells ("" is none). */
private val fills = listOf("", "#FFF2CC", "#FCE4D6", "#E2EFDA", "#DDEBF7", "#EDE7F6", "#F2F2F2", "#FFFF00", "#C6EFCE", "#FFC7CE")

private fun color(hex: String): Color? = runCatching { Color(android.graphics.Color.parseColor(hex)) }.getOrNull()

/**
 * The selected cell's format: number format (kind, decimal places, thousands separator, negative numbers in red),
 * bold/italic/underline, alignment, wrapping, fill and borders. Each change is applied at once as one Undo step.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ColumnScope.CellFormatSettings(viewModel: Off42ViewModel, file: OpenedFile, sheet: Int, address: String, readOnly: Boolean,
                                   number: Boolean = true, cell: Boolean = true) {
    val kit = cc.off42.office.ui.theme.LocalKit.current
    var format by remember(file.id, sheet, address) { mutableStateOf<CellFormat?>(null) }
    var error by remember(file.id, sheet, address) { mutableStateOf<String?>(null) }
    LaunchedEffect(file.version, sheet, address) {
        try {
            format = engine { spreadsheetCellFormat(file.bytes, file.extension, sheet.toUInt(), address) }
            error = null
        } catch (e: CancellationException) { throw e } catch (e: Exception) { error = e.message ?: e.toString() }
    }
    val scope = rememberCoroutineScope()
    val current = format
    error?.let { ErrorText(it) }
    if (current == null) return
    val enabled = !readOnly

    fun apply(next: CellFormat) {
        if (next == current) return
        format = next
        scope.launch {
            val changed = viewModel.transformFile(file.id) { latest ->
                spreadsheetSetFormat(latest.bytes, latest.extension, sheet.toUInt(), address, next)
            }
            if (!changed) format = current
        }
    }

    // Number (mobile v3 XlsFormat / TabXls): the kinds as chips, decimals, thousands, negatives in red.
    val kind = NumberKind.of(current.numberFormat)
    val numeric = kind in setOf(NumberKind.NUMBER, NumberKind.CURRENCY, NumberKind.PERCENT, NumberKind.SCIENTIFIC)
    if (number) {
        KitLabel(stringResource(R.string.number_format))
        FlowRow(Modifier.fillMaxWidth().testTag("cell-number-format"), horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            NumberKind.entries.forEach { picked ->
                KitChip(stringResource(picked.label), picked == kind, "cell-number-${picked.name.lowercase()}") {
                    if (!enabled) return@KitChip
                    val code = if (picked == NumberKind.CURRENCY) NumberKind.currencyCode() else picked.code
                    apply(current.copy(numberFormat = code, decimals = if (picked == NumberKind.NUMBER) 2u else current.decimals))
                }
            }
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(RoundedCornerShape(12.dp)).background(kit.surf).padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.decimal_places), Modifier.weight(1f), color = kit.text, fontSize = 15.sp)
            KitIconButton("minus", stringResource(R.string.fewer_decimals), "cell-decimals-less",
                { apply(current.copy(decimals = (current.decimals.toInt() - 1).coerceAtLeast(0).toUByte())) },
                enabled = enabled && numeric && current.decimals > 0u)
            Text(current.decimals.toString(), Modifier.testTag("cell-decimals"), color = kit.text, fontSize = 16.sp)
            KitIconButton("plus", stringResource(R.string.more_decimals), "cell-decimals-more",
                { apply(current.copy(decimals = (current.decimals.toInt() + 1).coerceAtMost(10).toUByte())) },
                enabled = enabled && numeric && current.decimals < 10u)
        }
        SwitchRow(stringResource(R.string.thousands_separator), current.thousands, enabled && numeric, "cell-thousands") {
            apply(current.copy(thousands = it))
        }
        SwitchRow(stringResource(R.string.negative_red), current.negativeRed, enabled && numeric, "cell-negative-red") {
            apply(current.copy(negativeRed = it))
        }
        if (current.negativeRed) Text(stringResource(R.string.negative_red_note), fontSize = 12.sp, color = kit.sub)
    }
    if (!cell) return

    // Cell: text style, alignment, wrap, fill and borders.
    KitLabel(stringResource(R.string.text_style))
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(kit.surf), horizontalArrangement = Arrangement.SpaceEvenly) {
        KitTool("bold", stringResource(R.string.text_bold), "cell-bold", active = current.bold, enabled = enabled) { apply(current.copy(bold = !current.bold)) }
        KitTool("italic", stringResource(R.string.text_italic), "cell-italic", active = current.italic, enabled = enabled) { apply(current.copy(italic = !current.italic)) }
        KitTool("underline", stringResource(R.string.text_underline), "cell-underline", active = current.underline, enabled = enabled) {
            apply(current.copy(underline = !current.underline))
        }
    }
    KitLabel(stringResource(R.string.alignment))
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(kit.surf), horizontalArrangement = Arrangement.SpaceEvenly) {
        listOf("left" to ("alignLeft" to R.string.align_left), "center" to ("alignCenter" to R.string.align_center),
            "right" to ("alignRight" to R.string.align_right)).forEach { (align, look) ->
            // Tapping the chosen alignment again returns to the automatic one (numbers right, text left).
            KitTool(look.first, stringResource(look.second), "cell-align-$align", active = current.align == align, enabled = enabled) {
                apply(current.copy(align = if (current.align == align) "general" else align))
            }
        }
        KitToolDivider()
        listOf("top" to ("valignTop" to R.string.valign_top), "middle" to ("valignMiddle" to R.string.valign_middle),
            "bottom" to ("valignBottom" to R.string.valign_bottom)).forEach { (align, look) ->
            KitTool(look.first, stringResource(look.second), "cell-valign-$align", active = current.valign == align, enabled = enabled) {
                apply(current.copy(valign = align))
            }
        }
    }
    SwitchRow(stringResource(R.string.wrap_text), current.wrap, enabled, "cell-wrap") { apply(current.copy(wrap = it)) }

    KitLabel(stringResource(R.string.fill_colour))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val none = stringResource(R.string.fill_none)
        fills.forEach { hex ->
            val chosen = current.fill.equals(hex, ignoreCase = true)
            Box(Modifier.size(36.dp).background(color(hex) ?: Color.White, CircleShape)
                .border(if (chosen) 3.dp else 1.dp, if (chosen) kit.accent else kit.line2, CircleShape)
                .clickable(enabled = enabled) { apply(current.copy(fill = hex)) }
                .semantics { contentDescription = hex.ifEmpty { none }; selected = chosen }
                .testTag("cell-fill-${hex.removePrefix("#").ifEmpty { "none" }}"), contentAlignment = Alignment.Center) {
                if (hex.isEmpty()) Icon(SuiteIcons.named("close"), null, Modifier.size(16.dp), tint = kit.sub)
            }
        }
    }

    KitLabel(stringResource(R.string.borders))
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(kit.surf), horizontalArrangement = Arrangement.SpaceEvenly) {
        val all = current.borderTop && current.borderRight && current.borderBottom && current.borderLeft
        val noBorder = !(current.borderTop || current.borderRight || current.borderBottom || current.borderLeft)
        KitTool("borderNone", stringResource(R.string.borders_none), "cell-border-none", active = noBorder, enabled = enabled) {
            apply(current.copy(borderTop = false, borderRight = false, borderBottom = false, borderLeft = false))
        }
        KitTool("borderOuter", stringResource(R.string.borders_all), "cell-border-all", active = all, enabled = enabled) {
            val on = !all
            apply(current.copy(borderTop = on, borderRight = on, borderBottom = on, borderLeft = on))
        }
        KitTool("borderTop", stringResource(R.string.borders_top), "cell-border-top", active = current.borderTop, enabled = enabled) {
            apply(current.copy(borderTop = !current.borderTop))
        }
        KitTool("borderBottom", stringResource(R.string.borders_bottom), "cell-border-bottom", active = current.borderBottom, enabled = enabled) {
            apply(current.copy(borderBottom = !current.borderBottom))
        }
        KitTool("borderLeft", stringResource(R.string.borders_left), "cell-border-left", active = current.borderLeft, enabled = enabled) {
            apply(current.copy(borderLeft = !current.borderLeft))
        }
        KitTool("borderRight", stringResource(R.string.borders_right), "cell-border-right", active = current.borderRight, enabled = enabled) {
            apply(current.copy(borderRight = !current.borderRight))
        }
    }
}

@Composable
private fun SwitchRow(label: String, checked: Boolean, enabled: Boolean, tag: String, onChange: (Boolean) -> Unit) {
    val kit = cc.off42.office.ui.theme.LocalKit.current
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f), color = if (enabled) kit.text else kit.dim, fontSize = 15.sp)
        KitSwitch(checked, tag, enabled = enabled, onChange = onChange)
    }
}
