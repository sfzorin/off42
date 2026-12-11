package cc.off42.office.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/**
 * The palette of the approved mobile kit (mobile v3, 2026-12-09; scratchpad mob2/gen_core.py LIGHT/DARK and APPS).
 * The app accent is the only per-app difference: [KitApp] overrides accent, accentText, on/onText (accent
 * container), fab/onFab and sel.
 */
@Immutable
data class KitColors(
    val dark: Boolean,
    val bg: Color, val surf: Color, val surf2: Color, val card: Color, val line: Color, val line2: Color,
    val text: Color, val sub: Color, val dim: Color,
    val accent: Color, val accentText: Color, val on: Color, val onText: Color, val fab: Color, val onFab: Color, val sel: Color,
    val desk: Color, val bar: Color, val sheet: Color, val handle: Color, val danger: Color,
    val toast: Color, val toastText: Color, val code: Color, val thumbBg: Color,
    val mdKeyword: Color, val mdString: Color, val mdComment: Color, val mdHeading: Color,
)

val KitLight = KitColors(
    dark = false,
    bg = Color(0xFFFFFFFF), surf = Color(0xFFEEF1F6), surf2 = Color(0xFFE4E8EF), card = Color(0xFFFFFFFF),
    line = Color(0xFFDFE3EA), line2 = Color(0xFFC4C8D0), text = Color(0xFF1B1C1F), sub = Color(0xFF5C6170), dim = Color(0xFFA3A7B0),
    accent = Color(0xFF2B6CDF), accentText = Color(0xFF2160CF), on = Color(0xFFD6E3FB), onText = Color(0xFF173B80),
    fab = Color(0xFFD6E3FB), onFab = Color(0xFF173B80), sel = Color(0xFFCFE0FB),
    desk = Color(0xFFF2F2F5), bar = Color(0xFFF6F7FA), sheet = Color(0xFFFFFFFF), handle = Color(0xFFC9CCD3), danger = Color(0xFFC5221F),
    toast = Color(0xFF2C2E34), toastText = Color(0xFFFFFFFF), code = Color(0xFFF3F4F6), thumbBg = Color(0xFFEEF1F6),
    mdKeyword = Color(0xFF8430CE), mdString = Color(0xFF188038), mdComment = Color(0xFF6B7280), mdHeading = Color(0xFF2160CF),
)

val KitDark = KitColors(
    dark = true,
    bg = Color(0xFF131418), surf = Color(0xFF22252C), surf2 = Color(0xFF2A2D35), card = Color(0xFF1B1D22),
    line = Color(0xFF343842), line2 = Color(0xFF4A4E58), text = Color(0xFFE9EAEE), sub = Color(0xFFA7ACB8), dim = Color(0xFF6C717D),
    accent = Color(0xFF3B6FD8), accentText = Color(0xFF8FB4FF), on = Color(0xFF2C4373), onText = Color(0xFFDCE7FF),
    fab = Color(0xFF3B6FD8), onFab = Color(0xFFFFFFFF), sel = Color(0xFF2C4373),
    desk = Color(0xFF1A1A1C), bar = Color(0xFF1B1D22), sheet = Color(0xFF1E2026), handle = Color(0xFF4A4E58), danger = Color(0xFFF28B82),
    toast = Color(0xFFE9EAEE), toastText = Color(0xFF131418), code = Color(0xFF22252C), thumbBg = Color(0xFF2A2D35),
    mdKeyword = Color(0xFFC58AF9), mdString = Color(0xFF81C995), mdComment = Color(0xFF9AA0A6), mdHeading = Color(0xFF8FB4FF),
)

/** The seven apps; each has its accent (light, dark): accent, accentText, on, onText, fab, onFab, sel. */
enum class KitApp(private val light: List<Long>?, private val darkTones: List<Long>?) {
    DOC(null, null),
    XLS(listOf(0xFF0E8A4A, 0xFF0B7A40, 0xFFD4F0DE, 0xFF0A4D28, 0xFFD4F0DE, 0xFF0A4D28, 0xFFD4F0DE),
        listOf(0xFF2FA866, 0xFF6FD69A, 0xFF1D4430, 0xFFC9F2D9, 0xFF2FA866, 0xFFFFFFFF, 0xFF1D4430)),
    PPT(listOf(0xFFE5671A, 0xFFB84D0E, 0xFFFDE3CF, 0xFF7A3208, 0xFFFDE3CF, 0xFF7A3208, 0xFFFDE3CF),
        listOf(0xFFE5671A, 0xFFFFAD73, 0xFF4A2A14, 0xFFFFDCC4, 0xFFE5671A, 0xFFFFFFFF, 0xFF4A2A14)),
    PDF(listOf(0xFFD81E35, 0xFFB3192C, 0xFFFBD9DD, 0xFF7D0F1D, 0xFFFBD9DD, 0xFF7D0F1D, 0xFFFBD9DD),
        listOf(0xFFE04A5C, 0xFFFF9AA6, 0xFF4D1D24, 0xFFFFD6DB, 0xFFE04A5C, 0xFFFFFFFF, 0xFF4D1D24)),
    IMG(listOf(0xFF6A2BD9, 0xFF5A22BD, 0xFFE6DCFB, 0xFF3B1590, 0xFFE6DCFB, 0xFF3B1590, 0xFFE6DCFB),
        listOf(0xFF8B5CF6, 0xFFC4A8FF, 0xFF33245A, 0xFFE6DCFF, 0xFF8B5CF6, 0xFFFFFFFF, 0xFF33245A)),
    SCN(listOf(0xFF0B8FA6, 0xFF087A8E, 0xFFD0F0F5, 0xFF05505D, 0xFFD0F0F5, 0xFF05505D, 0xFFD0F0F5),
        listOf(0xFF22B3C9, 0xFF7FDCEA, 0xFF14404A, 0xFFC8F3F9, 0xFF22B3C9, 0xFFFFFFFF, 0xFF14404A)),
    LBL(listOf(0xFFF2603A, 0xFFC8451F, 0xFFFDE0D6, 0xFF7D2810, 0xFFFDE0D6, 0xFF7D2810, 0xFFFDE0D6),
        listOf(0xFFF2603A, 0xFFFFAB91, 0xFF4D2418, 0xFFFFDCCF, 0xFFF2603A, 0xFFFFFFFF, 0xFF4D2418));

    fun colors(dark: Boolean): KitColors {
        val base = if (dark) KitDark else KitLight
        val tones = (if (dark) darkTones else light) ?: return base
        val c = tones.map { Color(it) }
        return base.copy(accent = c[0], accentText = c[1], on = c[2], onText = c[3], fab = c[4], onFab = c[5], sel = c[6])
    }
}

val LocalKit = staticCompositionLocalOf { KitLight }

/**
 * Gives [content] the colours of [app]: the kit palette and Material's primary roles (so switches, sliders and
 * progress bars follow the app accent). [forceDark] is the media palette (photo viewer, camera, slide show), dark in
 * both themes.
 */
@Composable
fun KitTheme(app: KitApp, forceDark: Boolean = false, content: @Composable () -> Unit) {
    val dark = forceDark || LocalKit.current.dark
    val kit = app.colors(dark)
    val base = MaterialTheme.colorScheme
    val scheme = base.copy(
        primary = if (dark) kit.accentText else kit.accent,
        primaryContainer = kit.on, onPrimaryContainer = kit.onText,
        secondaryContainer = kit.on, onSecondaryContainer = kit.onText,
    ).let {
        if (forceDark && !LocalKit.current.dark) it.copy(
            background = kit.bg, surface = kit.bg, onBackground = kit.text, onSurface = kit.text,
            surfaceVariant = kit.surf, onSurfaceVariant = kit.sub, surfaceContainer = kit.bar,
            surfaceContainerLow = kit.bar, surfaceContainerHigh = kit.surf, surfaceContainerHighest = kit.surf2,
            outline = kit.line2, outlineVariant = kit.line,
        ) else it
    }
    CompositionLocalProvider(LocalKit provides kit) {
        MaterialTheme(colorScheme = scheme, typography = MaterialTheme.typography, shapes = MaterialTheme.shapes, content = content)
    }
}
