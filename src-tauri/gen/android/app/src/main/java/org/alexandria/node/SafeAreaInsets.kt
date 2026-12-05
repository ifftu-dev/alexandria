package org.alexandria.node

import android.os.Build
import android.view.View
import android.webkit.WebView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.ceil

/**
 * The page's safe-area insets in physical pixels: the parts of the screen
 * the system bars and the camera cutout cover.
 *
 * Older WebViews leave the CSS environment insets at zero. The stylesheet
 * prefers these native values and applies each inset once.
 */
internal data class SafeAreaInsets(val top: Int, val bottom: Int, val left: Int, val right: Int) {
  /** The four CSS custom properties, in CSS pixels. */
  fun cssValues(density: Float): Map<String, String> = linkedMapOf(
    "--sat" to cssPixels(top, density),
    "--sab" to cssPixels(bottom, density),
    "--sal" to cssPixels(left, density),
    "--sar" to cssPixels(right, density),
  )

  companion object {
    // Chromium rounds up when converting the physical inset to CSS pixels.
    private fun cssPixels(px: Int, density: Float): String = "${ceil(px / density).toInt()}px"

    /**
     * A script that sets the properties on the document root. It answers
     * `true` once the app's document holds them, `false` while the WebView
     * still shows its blank start page.
     */
    fun script(css: Map<String, String>): String {
      val sets = css.entries.joinToString("") { (name, value) -> "s.setProperty('$name','$value');" }
      return "(function(){var r=document.documentElement;" +
        "if(!r||location.protocol==='about:')return false;" +
        "var s=r.style;$sets return true})()"
    }
  }
}

/**
 * Keeps the page's inset properties equal to the window's insets: on start,
 * once the page exists, and whenever they change (rotation, navigation mode,
 * the status bar swiped into view).
 */
internal class SafeAreaInjector(private val webView: WebView) {
  private var latest: Map<String, String>? = null
  private val retry = Runnable { latest?.let(::push) }

  fun install(content: View) {
    // Observe the activity's content view so the WebView retains its own
    // listener for CSS env() and keyboard viewport updates on all API levels.
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      // Before API 30 the compat status-bar inset can include its stable
      // height even in fullscreen. Only the cutout covers the top there.
      val barTypes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        WindowInsetsCompat.Type.systemBars()
      } else {
        WindowInsetsCompat.Type.navigationBars()
      }
      val bars = insets.getInsets(barTypes or WindowInsetsCompat.Type.displayCutout())
      val css = SafeAreaInsets(bars.top, bars.bottom, bars.left, bars.right)
        .cssValues(view.resources.displayMetrics.density)
      if (latest != css) {
        latest = css
        webView.removeCallbacks(retry)
        push(css)
      }
      ViewCompat.onApplyWindowInsets(view, insets)
    }
    ViewCompat.requestApplyInsets(content)
  }

  private fun push(css: Map<String, String>) {
    webView.evaluateJavascript(SafeAreaInsets.script(css)) { result ->
      // Insets can change again before the result from the renderer arrives.
      if (latest === css && result != "true" && webView.isAttachedToWindow) {
        webView.postDelayed(retry, 250L)
      }
    }
  }
}
