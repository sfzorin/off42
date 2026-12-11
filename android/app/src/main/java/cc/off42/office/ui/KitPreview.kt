package cc.off42.office.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.off42.office.ui.theme.KitApp
import cc.off42.office.ui.theme.KitTheme
import cc.off42.office.ui.theme.LocalKit

/**
 * The kit reference (canvas page "Стиль": KitBars, KitControls, KitOverlays, KitMedia) built from the real kit
 * components, so the owner can compare it with the canvas. Debug builds only (Settings > Components); the sample
 * texts are fixed English examples, not translated UI.
 */
@Composable
fun KitPreviewScreen(onDismiss: () -> Unit) {
    BackHandler(onBack = onDismiss)
    var page by remember { mutableIntStateOf(0) }
    var app by remember { mutableIntStateOf(0) }
    KitTheme(KitApp.entries[app], forceDark = page == 3) {
        val kit = LocalKit.current
        Column(Modifier.fillMaxSize().background(kit.bg).testTag("kit-preview")) {
            KitAppBar("Components", "Accent: " + KitApp.entries[app].name, navTag = "kit-close", onNav = onDismiss) {
                KitIconButton("palette", "Next app accent", "kit-accent", { app = (app + 1) % KitApp.entries.size })
            }
            KitChipRow {
                listOf("Bars", "Controls", "Overlays", "Media").forEachIndexed { i, name -> KitChip(name, page == i, "kit-page-$i") { page = i } }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (page) {
                    0 -> KitBarsSample()
                    1 -> KitControlsSample()
                    2 -> KitOverlaysSample()
                    else -> KitMediaSample()
                }
            }
        }
    }
}

@Composable
private fun Caption(text: String) {
    Text(text.uppercase(), Modifier.padding(start = 16.dp, top = 16.dp, bottom = 6.dp), fontSize = 11.sp, fontWeight = FontWeight.Bold,
        color = LocalKit.current.sub, letterSpacing = 0.6.sp)
}

@Composable
private fun KitBarsSample() {
    var query by remember { mutableStateOf("") }
    var bold by remember { mutableStateOf(true) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Caption("Home of every app")
        Row(Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(52.dp).background(LocalKit.current.surf, androidx.compose.foundation.shape.RoundedCornerShape(26.dp)),
            verticalAlignment = Alignment.CenterVertically) {
            KitIconButton("menu", "Menu", "kit-menu", {}, tint = LocalKit.current.sub, size = 44.dp)
            Text("Search by name and text", Modifier.weight(1f), color = LocalKit.current.sub, fontSize = 16.sp)
            KitIconButton("list", "List", "kit-layout", {}, tint = LocalKit.current.sub, size = 44.dp)
        }
        KitChipRow { listOf("All", "Word", "Markdown", "Text").forEachIndexed { i, t -> KitChip(t, i == 0, "kit-chip-$i") {} } }
        Caption("Viewing a file")
        KitAppBar("Supply contract", "Word · 248 KB", navTag = "kit-back") {
            KitIconButton("search", "Find", "kit-search", {})
            KitIconButton("comment", "Comments", "kit-comments", {})
            KitIconButton("more", "More", "kit-more", {})
        }
        Caption("Edit mode: Done check at the left")
        KitEditBar("Supply contract", onDone = {}, onUndo = {}, onRedo = {}, canUndo = true, canRedo = true) {
            KitIconButton("more", "More", "kit-more-2", {})
        }
        Caption("Several selected")
        KitSelectionBar(3, onClose = {}, onSelectAll = {}) { KitIconButton("more", "More", "kit-more-3", {}, tint = LocalKit.current.onText) }
        Caption("Search")
        KitSearchBar(query.ifEmpty { "suppl" }, { query = it }, "Find", onBack = {}, count = "2 of 9", onStep = {})
        Caption("Tool strip above the keyboard")
        KitToolStrip {
            KitTool("textColor", "Format", "kit-format") {}
            KitTool("plus", "Insert", "kit-insert") {}
            KitToolDivider()
            KitTool("bold", "Bold", "kit-bold", active = bold) { bold = !bold }
            KitTool("italic", "Italic", "kit-italic") {}
            KitTool("bulletList", "Bullets", "kit-bullets") {}
            KitTool("numberedList", "Numbering", "kit-numbered") {}
            KitTool("checkCircle", "Checklist", "kit-check") {}
        }
        Caption("Bottom action bar")
        KitActionBar(listOf(
            KitAction("share", "Share", "kit-a1") {}, KitAction("folder", "Move", "kit-a2") {}, KitAction("duplicate", "Copy", "kit-a3") {},
            KitAction("sign", "Sign", "kit-a4", active = true) {}, KitAction("trash", "Delete", "kit-a5", danger = true) {}))
    }
}

@Composable
private fun KitControlsSample() {
    var format by remember { mutableIntStateOf(0) }
    var mode by remember { mutableIntStateOf(0) }
    var password by remember { mutableStateOf(true) }
    var quality by remember { mutableFloatStateOf(0.85f) }
    var name by remember { mutableStateOf("Supply contract") }
    var colour by remember { mutableIntStateOf(4) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Caption("Main action of the screen")
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            KitFab("scanner", "Scan", "kit-fab-1", {})
            KitFab("pen", "Edit", "kit-fab-2", {})
        }
        Caption("Step and sheet buttons")
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            KitSecondaryButton("Back", "kit-secondary", {}, Modifier.weight(1f))
            KitPrimaryButton("Next", "kit-next", {}, Modifier.weight(1f))
        }
        KitPrimaryButton("Save", "kit-save", {}, Modifier.fillMaxWidth())
        Caption("Choices are chips")
        KitChoices(listOf("PDF", "Word (DOCX)", "ODT", "Markdown", "Text"), listOf("PDF", "Word (DOCX)", "ODT", "Markdown", "Text")[format],
            { it }, { "kit-format-$it" }) { format = listOf("PDF", "Word (DOCX)", "ODT", "Markdown", "Text").indexOf(it) }
        Caption("View modes are segments")
        KitSegmented(listOf("Preview", "Text"), mode, listOf("kit-seg-0", "kit-seg-1"), { mode = it })
        Caption("Setting")
        KitOption("Protect with a password", "The file opens only with the password", "kit-option") {
            KitSwitch(password, "kit-switch") { password = it }
        }
        KitSlider("Quality", "${(quality * 100).toInt()} %", quality, "kit-slider", { quality = it })
        Caption("Field and navigation")
        KitField(name, { name = it }, "kit-field", "File name", suffix = ".pdf")
        KitNavRow("folder", "Folder", "Documents", "kit-folder") {}
        Caption("Colours")
        KitSwatches(listOf(Color(0xFF1B1C1F), Color(0xFFD93025), Color(0xFFE8710A), Color(0xFF188038), Color(0xFF2B6CDF), Color(0xFF8430CE)),
            colour, { "kit-colour-$it" }, { "Colour ${it + 1}" }) { colour = it }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun KitOverlaysSample() {
    var sheet by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var size by remember { mutableIntStateOf(1) }
    var hidden by remember { mutableStateOf(true) }
    val kit = LocalKit.current
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.fillMaxWidth().background(Color.White).padding(16.dp)) {
            Text("The Supplier shall deliver the goods, and the Buyer shall accept and pay for them.", color = Color(0xFF1B1C1F), fontSize = 16.sp, lineHeight = 26.sp)
        }
        KitContextBar(listOf("Cut" to {}, "Copy" to {}, "Paste" to {}, "Select" to {}))
        Text("The dark bar above a selection: actions on text or an object.", fontSize = 13.sp, color = kit.sub)
        Box {
            KitSecondaryButton("Open the More menu", "kit-open-menu", { menu = true })
            KitMenu(menu, { menu = false }) {
                KitMenuItem("download", "Save as…", "kit-m1") { menu = false }
                KitMenuItem("share", "Share", "kit-m2") { menu = false }
                KitMenuDivider()
                KitMenuItem("trash", "Delete", "kit-m3", danger = true) { menu = false }
            }
        }
        KitToast("Ticked: \"Print the waybills\"", "Undo" to {})
        KitBanner("CSV opens as a table. Save as XLSX to keep formulas and formatting.", listOf("Save as XLSX" to {}))
        KitPageHint("Page 2 of 7")
        KitPrimaryButton("Open a bottom sheet", "kit-open-sheet", { sheet = true }, Modifier.fillMaxWidth())
        Spacer(Modifier.height(24.dp))
    }
    if (sheet) KitSheet("Bottom sheet", "kit-sheet", { sheet = false }, primary = "Apply" to { sheet = false }) {
        Text("Every sheet: handle, title, close button, one main button at the bottom.", fontSize = 13.sp, color = kit.sub)
        KitChoices(listOf("Better", "Normal", "Smaller"), listOf("Better", "Normal", "Smaller")[size], { it }, { "kit-size-$it" }) {
            size = listOf("Better", "Normal", "Smaller").indexOf(it)
        }
        KitOption("Remove hidden data", tag = "kit-hidden") { KitSwitch(hidden, "kit-hidden-switch") { hidden = it } }
    }
}

@Composable
private fun KitMediaSample() {
    val kit = LocalKit.current
    Column(Modifier.fillMaxSize().background(Color.Black)) {
        KitAppBar("IMG_2041.HEIC", "Yesterday, 19:42", navTag = "kit-media-back") {
            KitIconButton("share", "Share", "kit-media-share", {})
            KitIconButton("more", "More", "kit-media-more", {})
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            Box(Modifier.fillMaxWidth().aspectRatio(4f / 3f).background(Brush.verticalGradient(listOf(Color(0xFF5B3B8C), Color(0xFFF08A5D), Color(0xFFFFD08A)))))
        }
        Text("Photos, camera and slide shows use the same parts on the dark palette, in either theme.",
            Modifier.padding(16.dp), color = kit.sub, fontSize = 14.sp)
        KitActionBar(listOf(
            KitAction("adjust", "Edit", "kit-media-1") {}, KitAction("pen", "Markup", "kit-media-2") {}, KitAction("scanText", "Text", "kit-media-3") {},
            KitAction("info", "Info", "kit-media-4") {}, KitAction("trash", "Delete", "kit-media-5", danger = true) {}))
    }
}
