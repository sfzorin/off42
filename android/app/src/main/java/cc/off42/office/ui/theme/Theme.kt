package cc.off42.office.ui.theme

import android.content.Context
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/*
 * The approved mobile palette (mobile v2, 2026-12-08, the mockups' renderVals): white screens with
 * pale grey-blue surfaces, accent #2b6cdf, a pale blue FAB with a dark blue icon (a solid blue FAB with a white icon
 * in the dark theme). Pages and slides stay white in both themes.
 */
private val Accent = Color(0xFF2B6CDF)

private val Light = lightColorScheme(
    primary = Accent,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD6E3FB),
    onPrimaryContainer = Color(0xFF173B80),
    secondary = Color(0xFF2160CF),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFD6E3FB),
    onSecondaryContainer = Color(0xFF173B80),
    tertiary = Color(0xFF2160CF),
    background = Color.White,
    onBackground = Color(0xFF1B1C1F),
    surface = Color.White,
    onSurface = Color(0xFF1B1C1F),
    surfaceVariant = Color(0xFFEEF1F6),
    onSurfaceVariant = Color(0xFF5C6170),
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color(0xFFF6F7FA),
    surfaceContainer = Color(0xFFF6F7FA),
    surfaceContainerHigh = Color(0xFFEEF1F6),
    surfaceContainerHighest = Color(0xFFE4E7ED),
    outline = Color(0xFFB9BEC8),
    outlineVariant = Color(0xFFDFE3EA),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF8FB4FF),
    onPrimary = Color(0xFF0B2A66),
    primaryContainer = Color(0xFF3B6FD8),
    onPrimaryContainer = Color.White,
    secondary = Color(0xFF8FB4FF),
    onSecondary = Color(0xFF0B2A66),
    secondaryContainer = Color(0xFF2C4373),
    onSecondaryContainer = Color(0xFFDCE7FF),
    tertiary = Color(0xFF8FB4FF),
    background = Color(0xFF131418),
    onBackground = Color(0xFFE9EAEE),
    surface = Color(0xFF131418),
    onSurface = Color(0xFFE9EAEE),
    surfaceVariant = Color(0xFF22252C),
    onSurfaceVariant = Color(0xFFA7ACB8),
    surfaceContainerLowest = Color(0xFF0D0E11),
    surfaceContainerLow = Color(0xFF1B1D22),
    surfaceContainer = Color(0xFF1B1D22),
    surfaceContainerHigh = Color(0xFF22252C),
    surfaceContainerHighest = Color(0xFF2A2D35),
    outline = Color(0xFF4A4E58),
    outlineVariant = Color(0xFF343842),
)

/**
 * The desk behind pages and sheets and the page itself. The page stays white in both themes; only the desk darkens.
 */
@Immutable
data class PaperColors(val desk: Color, val page: Color, val ink: Color, val pageLine: Color)

private val LightPaper = PaperColors(desk = Color(0xFFE4E7ED), page = Color.White, ink = Color(0xFF1B1C1F), pageLine = Color(0x1F000000))
private val DarkPaper = PaperColors(desk = Color(0xFF0D0E11), page = Color.White, ink = Color(0xFF1B1C1F), pageLine = Color(0x33000000))

val LocalPaper = staticCompositionLocalOf { LightPaper }

/** Colours of the approved mobile screens that Material has no role for. */
@Immutable
data class MobileColors(
    /** The round FAB (pencil, "+"): pale blue with a dark icon, solid blue with a white icon in the dark theme. */
    val fab: Color, val onFab: Color,
    /** Links and accent text ("All templates", "New"). */
    val accentText: Color,
    /** Selected text behind the caret, and a selected cell range. */
    val selection: Color, val rangeFill: Color,
    /** A dark chip over content ("Page 1 of 7"). */
    val chip: Color, val onChip: Color,
    /** A pressed toggle in a bottom sheet (B in the "A" sheet). */
    val on: Color, val onText: Color,
    /** Bars above the keyboard and grid headers. */
    val bar: Color, val line: Color,
)

private val LightMobile = MobileColors(
    fab = Color(0xFFD6E3FB), onFab = Color(0xFF173B80), accentText = Color(0xFF2160CF),
    selection = Color(0xFFCFE0FB), rangeFill = Color(0xFFE8F0FD), chip = Color(0xFF3A3D44), onChip = Color.White,
    on = Color(0xFFD6E3FB), onText = Color(0xFF173B80), bar = Color(0xFFF6F7FA), line = Color(0xFFDFE3EA),
)
private val DarkMobile = MobileColors(
    fab = Color(0xFF3B6FD8), onFab = Color.White, accentText = Color(0xFF8FB4FF),
    selection = Color(0xFF2C4373), rangeFill = Color(0xFF1F2C47), chip = Color(0xFF2A2D35), onChip = Color(0xFFE9EAEE),
    on = Color(0xFF2C4373), onText = Color(0xFFDCE7FF), bar = Color(0xFF1B1D22), line = Color(0xFF343842),
)

val LocalMobile = staticCompositionLocalOf { LightMobile }

/** "system", "light" or "dark" (Settings in the drawer). */
const val THEME_KEY = "theme"

fun themePreference(context: Context): String =
    context.getSharedPreferences("settings", Context.MODE_PRIVATE).getString(THEME_KEY, "system") ?: "system"

fun setThemePreference(context: Context, value: String) =
    context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putString(THEME_KEY, value).apply()

@Composable
fun Off42Theme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    androidx.compose.runtime.CompositionLocalProvider(
        LocalPaper provides if (dark) DarkPaper else LightPaper,
        LocalMobile provides if (dark) DarkMobile else LightMobile,
        LocalKit provides if (dark) KitDark else KitLight,
    ) {
        MaterialTheme(colorScheme = if (dark) Dark else Light, content = content)
    }
}
