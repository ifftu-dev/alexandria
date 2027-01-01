// The page's side of backend commands, installed with `Builder::invoke_system`
// (see command_gate.rs). It is Tauri 2.11.5's scripts/ipc-protocol.js with
// scripts/process-ipc-message-fn.js inlined, plus the check at the top: only a
// top-level document at one of the app's own addresses gets the bridge and the
// key Tauri asks for on every call.

;(function () {
  if (window !== window.top) return
  const here = `${window.location.protocol}//${window.location.host}`
  if (!__APP_ADDRESSES__.includes(here)) return

  // Never reachable from the page: declared here, not on `window`.
  const invokeKey = __INVOKE_KEY__
  const fetchChannelDataCommand = 'plugin:__TAURI_CHANNEL__|fetch'
  // Android cannot read the request body of a custom scheme.
  const canUseCustomProtocol = __OS_NAME__ !== 'android'
  let customProtocolIpcFailed = false

  function processIpcMessage(message) {
    if (
      message instanceof ArrayBuffer
      || ArrayBuffer.isView(message)
      || Array.isArray(message)
    ) {
      return { contentType: 'application/octet-stream', data: message }
    }
    const data = JSON.stringify(message, (_k, val) => {
      const SERIALIZE_TO_IPC_FN = '__TAURI_TO_IPC_KEY__'

      if (val instanceof Map) {
        return Object.fromEntries(val.entries())
      } else if (val instanceof Uint8Array) {
        return Array.from(val)
      } else if (val instanceof ArrayBuffer) {
        return Array.from(new Uint8Array(val))
      } else if (
        typeof val === 'object'
        && val !== null
        && SERIALIZE_TO_IPC_FN in val
      ) {
        return val[SERIALIZE_TO_IPC_FN]()
      } else {
        return val
      }
    })
    return { contentType: 'application/json', data }
  }

  function sendIpcMessage(message) {
    const { cmd, callback, error, payload, options } = message

    if (
      !customProtocolIpcFailed
      && (canUseCustomProtocol || cmd === fetchChannelDataCommand)
    ) {
      const { contentType, data } = processIpcMessage(payload)

      const headers = new Headers((options && options.headers) || {})
      headers.set('Content-Type', contentType)
      headers.set('Tauri-Callback', callback)
      headers.set('Tauri-Error', error)
      headers.set('Tauri-Invoke-Key', invokeKey)

      fetch(window.__TAURI_INTERNALS__.convertFileSrc(cmd, 'ipc'), {
        method: 'POST',
        body: data,
        headers
      })
        .then((response) => {
          const callbackId =
            response.headers.get('Tauri-Response') === 'ok' ? callback : error
          // Android duplicates the content type, hence the split.
          switch ((response.headers.get('content-type') || '').split(',')[0]) {
            case 'application/json':
              return response.json().then((r) => [callbackId, r])
            case 'text/plain':
              return response.text().then((r) => [callbackId, r])
            default:
              return response.arrayBuffer().then((r) => [callbackId, r])
          }
        })
        .then(
          ([callbackId, data]) => {
            window.__TAURI_INTERNALS__.runCallback(callbackId, data)
          },
          (e) => {
            console.warn(
              'IPC custom protocol failed, Tauri will now use the postMessage interface instead',
              e
            )
            // The webview or a content policy refused the scheme; use the
            // message channel from here on.
            customProtocolIpcFailed = true
            sendIpcMessage(message)
          }
        )
    } else {
      const { data } = processIpcMessage({
        cmd,
        callback,
        error,
        options: {
          ...options,
          customProtocolIpcBlocked: customProtocolIpcFailed
        },
        payload,
        __TAURI_INVOKE_KEY__: invokeKey
      })
      window.ipc.postMessage(data)
    }
  }

  Object.defineProperty(window.__TAURI_INTERNALS__, 'postMessage', {
    value: sendIpcMessage
  })
})()
