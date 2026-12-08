package cc.off42.office

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.off42.office.ui.ProductIcon
import kotlin.math.abs
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ProductArtworkTest {
    @get:Rule val compose = createComposeRule()

    @Test fun eachSectionDrawsItsFullColourProductIcon() {
        val resources = InstrumentationRegistry.getInstrumentation().targetContext.resources
        val icons = mapOf(
            Section.DOCUMENTS to R.drawable.doc42_128,
            Section.SPREADSHEETS to R.drawable.xls42_128,
            Section.PRESENTATIONS to R.drawable.ppt42_128,
            Section.PDF to R.drawable.pdf42_128,
            Section.IMAGES to R.drawable.img42_128,
            Section.SCANS to R.drawable.scn42_128,
            Section.LABELS to R.drawable.lbl42_128,
        )
        compose.setContent {
            Column {
                icons.keys.forEach { section -> ProductIcon(section, Modifier.size(32.dp).testTag(section.name)) }
            }
        }
        icons.forEach { (section, resource) ->
            val actual = compose.onNodeWithTag(section.name).captureToImage().asAndroidBitmap()
                .copy(Bitmap.Config.ARGB_8888, false)
            val original = BitmapFactory.decodeResource(resources, resource)
            val expected = Bitmap.createScaledBitmap(original, actual.width, actual.height, true)
            var difference = 0L
            var count = 0
            for (y in 0 until actual.height) for (x in 0 until actual.width) {
                val reference = expected.getPixel(x, y)
                if (Color.alpha(reference) < 250) continue
                val rendered = actual.getPixel(x, y)
                difference += abs(Color.red(reference) - Color.red(rendered)) +
                    abs(Color.green(reference) - Color.green(rendered)) + abs(Color.blue(reference) - Color.blue(rendered))
                count++
            }
            assertTrue("$section must draw an opaque graphic", count > actual.width * actual.height / 4)
            assertTrue("$section colour difference ${difference / (3.0 * count)}", difference < 3L * count * 8)
        }
    }
}
