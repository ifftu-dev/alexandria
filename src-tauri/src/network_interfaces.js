// Put in front of `content_limits.js`, and the whole of what the webview
// itself runs in every frame (`untrusted_page.rs`). Inside one function there,
// so nothing here is a global.

function hide(target, name) {
  if (!target) return;
  try {
    delete target[name];
  } catch (_) {}
  try {
    if (name in target) {
      Object.defineProperty(target, name, {
        value: undefined,
        writable: false,
        configurable: false,
      });
    }
  } catch (_) {}
  try {
    if (target[name] !== undefined) target[name] = undefined;
  } catch (_) {}
}

// Interfaces that reach another machine or another document without asking
// the content policy.
function hideNetworkInterfaces(win) {
  [
    'RTCPeerConnection',
    'webkitRTCPeerConnection',
    'mozRTCPeerConnection',
    'RTCDataChannel',
    'RTCIceCandidate',
    'RTCSessionDescription',
    'RTCRtpSender',
    'RTCRtpReceiver',
    'RTCRtpTransceiver',
    'RTCDtlsTransport',
    'RTCIceTransport',
    'RTCSctpTransport',
    'RTCCertificate',
    'WebTransport',
    'BroadcastChannel',
    'SharedWorker',
  ].forEach(function (name) {
    hide(win, name);
  });
}
