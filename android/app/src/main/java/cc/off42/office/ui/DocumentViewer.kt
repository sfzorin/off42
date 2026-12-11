package cc.off42.office.ui

import android.annotation.SuppressLint
import android.view.View
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import cc.off42.office.typesOnPage
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.viewinterop.AndroidView
import cc.off42.office.DocumentView
import cc.off42.office.documentViewHtml
import cc.off42.office.documentViews
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import cc.off42.office.FileContent
import cc.off42.office.Off42ViewModel
import cc.off42.office.OpenedFile
import cc.off42.office.R
import java.io.ByteArrayInputStream

@Composable
fun DocumentViewer(file: OpenedFile, content: FileContent.Document, viewState: androidx.compose.runtime.MutableState<DocumentView>,
                   rendered: RenderedPages, list: androidx.compose.foundation.lazy.LazyListState, viewModel: Off42ViewModel? = null) {
    var view by viewState
    val views = documentViews(file.extension)
    // Word, OpenDocument and RTF files are typed on in the Continuous view; Pages shows the print layout.
    val typing = view == DocumentView.CONTINUOUS && typesOnPage(file.extension) && viewModel != null
    Column(Modifier.fillMaxSize().then(if (typing) Modifier.imePadding() else Modifier).viewShortcuts(views) { view = it }) {
        val info = content.info
        val description = stringResource(R.string.doc_preview)
        val preview = Modifier.weight(1f).semantics { contentDescription = description }.testTag("doc-preview")
        if (view == DocumentView.PAGES) DocumentPages(content.html, preview, rendered, list)
        else if (typing && viewModel != null) PageTyping(viewModel, file, preview)
        else DocumentPreview(documentViewHtml(content.html, view), preview)
        val stats = stringResource(R.string.doc_stats, info.words.toString(), info.characters.toString(), info.paragraphs.toString())
        // While typing on a phone the format bar sits right above the keyboard; the status bar returns with it closed.
        val keyboard = imeShown()
        if (!(typing && keyboard && !LocalWideLayout.current)) DocumentStatusBar(formatName(file.extension) + " · " + stats, views, view, labelTag = "doc-stats") { view = it }
    }
}

/**
 * The engine's HTML in a WebView that runs no scripts and loads nothing: no network (the app has no INTERNET
 * permission, and every subresource request is answered empty), no file or content access.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
internal fun DocumentPreview(html: String, modifier: Modifier) {
    AndroidView(
        modifier = modifier.clipToBounds(),
        factory = { context ->
            WebView(context).apply {
                // This static preview shares a Compose window with the file toolbar and edit sheet.
                setLayerType(View.LAYER_TYPE_SOFTWARE, null)
                settings.javaScriptEnabled = false
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                settings.blockNetworkLoads = true
                settings.blockNetworkImage = true
                settings.builtInZoomControls = true
                settings.displayZoomControls = false
                settings.loadWithOverviewMode = true
                settings.useWideViewPort = false
                webViewClient = object : WebViewClient() {
                    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
                        if (request.url.scheme == "data") null
                        else WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))

                    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true
                }
            }
        },
        update = { view ->
            if (view.tag != html) {
                view.tag = html
                view.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
            }
        },
    )
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun imeShown(): Boolean = androidx.compose.foundation.layout.WindowInsets.isImeVisible
