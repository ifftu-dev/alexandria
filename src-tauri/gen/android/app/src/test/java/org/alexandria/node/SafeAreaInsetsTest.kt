package org.alexandria.node

import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Locale

class SafeAreaInsetsTest {
  @Test fun physicalPixelsBecomeCssPixels() {
    // A 1080x2400 Pixel at density 2.625: 63 px of gesture bar is 24 CSS px,
    // Chromium rounds 136 px of cutout up to 52 CSS px.
    val css = SafeAreaInsets(top = 136, bottom = 63, left = 0, right = 0).cssValues(2.625f)
    assertEquals(
      mapOf("--sat" to "52px", "--sab" to "24px", "--sal" to "0px", "--sar" to "0px"),
      css,
    )
  }

  @Test fun sideInsetsFollowTheLandscapeNavigationBar() {
    val css = SafeAreaInsets(top = 0, bottom = 0, left = 136, right = 126).cssValues(2.625f)
    assertEquals("52px", css["--sal"])
    assertEquals("48px", css["--sar"])
  }

  @Test fun cssLengthsAreIndependentOfTheDeviceLocale() {
    val saved = Locale.getDefault()
    try {
      Locale.setDefault(Locale.GERMANY)
      val css = SafeAreaInsets(top = 136, bottom = 0, left = 0, right = 0).cssValues(2.625f)
      assertEquals("52px", css["--sat"])
    } finally {
      Locale.setDefault(saved)
    }
  }
}
