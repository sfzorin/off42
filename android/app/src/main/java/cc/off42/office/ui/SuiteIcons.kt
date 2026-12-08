package cc.off42.office.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

/**
 * The suite icon set (design/icons/suite-icons.json, approved 2026-12-08): thin strokes on a
 * 24-unit grid, the same drawings as the desktop and web apps. Use with `Icon(SuiteIcons.named("undo"), …)`;
 * `Icon` tints the black strokes with the content colour.
 */
object SuiteIcons {
    private val cache = HashMap<String, ImageVector>()

    /** Whether the set has an icon or alias of this name. */
    fun has(name: String): Boolean = (SuiteIconData.aliases[name] ?: name) in SuiteIconData.icons

    /** The icon of this name (or alias); the plain file icon for an unknown name. */
    fun named(name: String): ImageVector = synchronized(cache) { cache.getOrPut(name) { build(name) } }

    private fun build(name: String): ImageVector {
        val key = SuiteIconData.aliases[name] ?: name
        val raw = SuiteIconData.icons[key] ?: SuiteIconData.icons.getValue("file")
        val filled = raw.startsWith("!")
        val nodes = PathParser().parsePathString(raw.removePrefix("!")).toNodes()
        return ImageVector.Builder(
            name = "suite.$key",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).addPath(
            pathData = nodes,
            pathFillType = PathFillType.EvenOdd,
            fill = if (filled) SolidColor(Color.Black) else null,
            stroke = if (filled) null else SolidColor(Color.Black),
            strokeLineWidth = SuiteIconData.STROKE,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        ).build()
    }
}
