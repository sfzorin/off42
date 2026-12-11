package cc.off42.office

import cc.off42.mobile.PdfPage

/**
 * A point on a page as shown (fractions of its width and height from the top left, the page's /Rotate applied, as
 * PdfRenderer draws it) in PDF points on the unrotated page with the origin at the bottom left, as the engine's
 * pdfAddAnnotation and pdfPlaceImage take them.
 */
fun displayToPdf(u: Double, v: Double, page: PdfPage): Pair<Double, Double> {
    val width = page.x1 - page.x0
    val height = page.y1 - page.y0
    return when (((page.rotation % 360) + 360) % 360) {
        90 -> page.x0 + v * width to page.y0 + u * height
        180 -> page.x1 - u * width to page.y0 + v * height
        270 -> page.x1 - v * width to page.y1 - u * height
        else -> page.x0 + u * width to page.y1 - v * height
    }
}
