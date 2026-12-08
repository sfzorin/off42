package cc.off42.office.ui

import android.annotation.SuppressLint
import android.view.View
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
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
fun DocumentViewer(viewModel: Off42ViewModel, file: OpenedFile, content: FileContent.Document) {
    var view by rememberDocumentView(file)
    val views = documentViews(file.extension)
    Column(Modifier.fillMaxSize().viewShortcuts(views) { view = it }) {
        DocumentSaveBar(file, {}, viewModel)
        val info = content.info
        val description = stringResource(R.string.doc_preview)
        val preview = Modifier.weight(1f).semantics { contentDescription = description }.testTag("doc-preview")
        if (view == DocumentView.PAGES) DocumentPages(file, content.html, preview)
        else DocumentPreview(documentViewHtml(content.html, view), preview)
        val stats = stringResource(R.string.doc_stats, info.words.toString(), info.characters.toString(), info.paragraphs.toString())
        DocumentStatusBar(formatName(file.extension) + " · " + stats, views, view, labelTag = "doc-stats") { view = it }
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
