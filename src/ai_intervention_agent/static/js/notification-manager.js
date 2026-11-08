// The i18n module answers with the key itself when it has no entry. A caller that cannot show a
// raw key (a desktop notification) passes the sentence to use instead as ``fallback``.
//
// R884: this used to be called ``t``, like the two-argument helper in app.js, and the page loads
// both as classic scripts into one global scope: app.js loads later, so *its* ``t`` replaced this
// one and the ``fallback`` was silently ignored - a notification with no translation showed the
// raw key.  The two were never copies of each other.  Each file now owns its own name, which is
// also why this one still works when the file is loaded alone.
function tOrFallback(key, params, fallback) {
  try {
    if (window.AIIA_I18N && typeof window.AIIA_I18N.t === 'function') {
      const text = window.AIIA_I18N.t(key, params)
      if (fallback === undefined || (typeof text === 'string' && text !== '' && text !== key)) {
        return text
      }
    }
  } catch (_e) { }
  return fallback === undefined ? key : fallback
}

const DEFAULT_NOTIFICATION_SOUND_URL = '/sounds/deng.wav'
const AUTO_PERMISSION_REQUEST_LISTENER_OPTIONS = {
  once: true,
  passive: true
}

// R1035: how long a sound waits for a locked audio context before it is given up (see playSound),
// and the gestures that unlock one. A browser keeps an AudioContext locked until the person has
// used the page, and resume() before that is a promise that does not settle. ``touchend``, not
// ``touchstart``: iOS Safari counts only the end of a touch.
const AUDIO_RESUME_WAIT_MS = 300
const AUDIO_UNLOCK_EVENTS = ['click', 'keydown', 'touchend']
const AUDIO_UNLOCK_LISTENER_OPTIONS = { passive: true }

const CUSTOM_SOUND_LS_KEY = 'aiia.notif.customSound.v1'
const CUSTOM_SOUND_MAX_BYTES = 700 * 1024

const CUSTOM_SOUND_MAX_DURATION_S = 30
const CUSTOM_SOUND_ALLOWED_MIMES = [
  'audio/mpeg',
  'audio/wav',
  'audio/wave',
  'audio/x-wav',
  'audio/ogg',
  'audio/webm',
  'audio/aac',
  'audio/mp4',
  'audio/flac',
  'audio/x-m4a',
  'audio/m4a',
  'audio/x-flac',
  'audio/vnd.wave'
]
// R963: a browser derives the type of a chosen file from its extension, and they disagree (Chrome
// and Safari call .m4a audio/x-m4a, Firefox may call it video/mp4), so one of these extensions is
// enough as well; decoding the file is the real check.
const CUSTOM_SOUND_ALLOWED_EXTENSIONS = ['mp3', 'wav', 'ogg', 'oga', 'opus', 'm4a', 'flac', 'webm', 'aac']

function customSoundExtension(name) {
  const text = String(name || '')
  const dot = text.lastIndexOf('.')
  return dot > 0 ? text.slice(dot + 1).toLowerCase() : ''
}

// R1022: the bytes of a ``data:`` URI, read here and not fetched.  A ``fetch`` is a connection, and
// the page's Content-Security-Policy says ``connect-src 'self'``, so the browser refused it: the
// trial decode of an upload and the reload of the kept sound both ended in "could not decode", for
// every file.  Only the base64 form is taken: it is the only one ``readAsDataURL`` writes, and
// everything else (or text that is not valid base64: ``atob`` throws) is not a sound.
function customSoundBytes(dataUri) {
  const text = String(dataUri)
  const comma = text.indexOf(',')
  if (!text.startsWith('data:') || comma < 0 || !/;base64$/i.test(text.slice(5, comma))) {
    throw new Error('not a base64 data URI')
  }
  const binary = atob(text.slice(comma + 1))
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i)
  }
  return bytes.buffer
}

class NotificationManager {
  constructor() {
    this.isSupported = 'Notification' in window
    this.permission = this.isSupported ? Notification.permission : 'denied'
    this.audioContext = null
    this.audioBuffers = new Map()
    this.audioUnlockHandler = null
    this.audioStateWatched = false
    this.serviceWorkerRegistration = null
    this.initPromise = null
    this.permissionRequestPromise = null
    this.autoPermissionListenersBound = false
    this.boundPermissionRequestHandler = null
    this._titleFlashInterval = null
    this._titleFlashOriginalTitle = null
    // R1070: the last fallback that spoke, with a running number, so that ``sendNotification`` can tell
    // whether a fallback was raised during its own call and what it said.
    this._fallbackSeq = 0
    this._lastFallback = null
    this.config = {
      enabled: true,
      webEnabled: true,
      soundEnabled: true,
      soundVolume: 0.8,
      soundMute: false,
      autoRequestPermission: true,
      timeout: 5000,

      icon: '/icons/icon-192.png',
      mobileOptimized: true,
      mobileVibrate: true
    }
  }

  async init() {
    if (this.initPromise) {
      return this.initPromise
    }

    this.initPromise = (async () => {
      console.debug('Initializing notification manager…')
      try {
        const hostname =
          window.location && typeof window.location.hostname === 'string'
            ? window.location.hostname
            : ''
        const origin =
          window.location && typeof window.location.origin === 'string'
            ? window.location.origin
            : ''
        const secureContext =
          typeof window.isSecureContext === 'boolean' ? window.isSecureContext : null
        console.debug(
          '[notification env] hostname:',
          hostname,
          'isSecureContext:',
          secureContext,
          'origin:',
          origin
        )
      } catch (e) {

      }
      this.syncPermissionState()

      if (!this.isSupported) {
        console.debug('Browser does not support Web Notification API')
      } else {
        this.bindAutoPermissionRequest()
      }

      await this.registerServiceWorker()

      await this.initAudio()
      console.debug('Notification manager initialized')
    })()

    return this.initPromise
  }

  syncPermissionState() {
    this.permission = this.isSupported ? Notification.permission : 'denied'
    return this.permission
  }

  supportsServiceWorkerNotifications() {
    return (
      typeof navigator !== 'undefined' &&
      'serviceWorker' in navigator &&
      Boolean(window.isSecureContext)
    )
  }

  async registerServiceWorker() {
    if (!this.supportsServiceWorkerNotifications()) {
      if (typeof window.isSecureContext === 'boolean' && window.isSecureContext === false) {
        console.debug('Not in a secure context; cannot register notification service worker')
      }
      return null
    }

    if (this.serviceWorkerRegistration) {
      return this.serviceWorkerRegistration
    }

    try {
      await navigator.serviceWorker.register('/notification-service-worker.js')
      this.serviceWorkerRegistration = await navigator.serviceWorker.ready
      console.debug('Notification service worker registered')
      return this.serviceWorkerRegistration
    } catch (error) {
      console.warn('Notification service worker registration failed:', error)
      return null
    }
  }

  bindAutoPermissionRequest() {
    if (!this.isSupported) return

    if (typeof window.isSecureContext === 'boolean' && window.isSecureContext === false) {
      this.removeAutoPermissionRequestListeners()
      return
    }

    if (!this.config.autoRequestPermission || this.syncPermissionState() !== 'default') {
      this.removeAutoPermissionRequestListeners()
      return
    }

    if (this.autoPermissionListenersBound) {
      return
    }

    this.boundPermissionRequestHandler = () => {
      if (!this.config.autoRequestPermission) {
        this.removeAutoPermissionRequestListeners()
        return
      }

      if (this.syncPermissionState() !== 'default') {
        this.removeAutoPermissionRequestListeners()
        return
      }

      this.removeAutoPermissionRequestListeners()
      this.requestPermission({ requireUserGesture: false }).finally(() => {
        if (!this.config.autoRequestPermission || this.syncPermissionState() !== 'default') {
          this.removeAutoPermissionRequestListeners()
          return
        }
        this.bindAutoPermissionRequest()
      })
    }
    this.addAutoPermissionRequestListeners()

    this.autoPermissionListenersBound = true
  }

  addAutoPermissionRequestListeners() {
    const handler = this.boundPermissionRequestHandler
    document.addEventListener('click', handler, AUTO_PERMISSION_REQUEST_LISTENER_OPTIONS)
    document.addEventListener('keydown', handler, AUTO_PERMISSION_REQUEST_LISTENER_OPTIONS)
    document.addEventListener('touchstart', handler, AUTO_PERMISSION_REQUEST_LISTENER_OPTIONS)
  }

  removeAutoPermissionRequestListeners() {
    if (!this.autoPermissionListenersBound || !this.boundPermissionRequestHandler) {
      return
    }

    this.removeBoundAutoPermissionRequestListeners()

    this.autoPermissionListenersBound = false
    this.boundPermissionRequestHandler = null
  }

  removeBoundAutoPermissionRequestListeners() {
    const handler = this.boundPermissionRequestHandler
    document.removeEventListener('click', handler)
    document.removeEventListener('keydown', handler)
    document.removeEventListener('touchstart', handler)
  }

  async requestPermission({ requireUserGesture = true } = {}) {
    if (!this.isSupported) {
      console.debug('Browser does not support Web Notification API')
      return false
    }

    this.syncPermissionState()
    if (this.permission === 'granted') {
      return true
    }

    if (this.permission === 'denied') {
      return false
    }

    if (typeof window.isSecureContext === 'boolean' && window.isSecureContext === false) {
      console.debug('Not in a secure context; browser will not prompt for notification permission')
      return false
    }

    if (
      requireUserGesture &&
      navigator.userActivation &&
      navigator.userActivation.isActive === false
    ) {
      console.debug('Notification permission request requires user gesture; deferred to next interaction')
      this.bindAutoPermissionRequest()
      return false
    }

    if (this.permissionRequestPromise) {
      return this.permissionRequestPromise
    }

    try {
      this.permissionRequestPromise = (async () => {
        if (Notification.requestPermission.length === 0) {
          this.permission = await Notification.requestPermission()
        } else {
          this.permission = await new Promise(resolve => {
            Notification.requestPermission(resolve)
          })
        }

        console.debug(`Notification permission state: ${this.permission}`)
        window.dispatchEvent(
          new CustomEvent('notification-permission-changed', {
            detail: { permission: this.permission }
          })
        )
        return this.permission === 'granted'
      })()

      return await this.permissionRequestPromise
    } catch (error) {
      console.error('Request notification permission failed:', error)
      return false
    } finally {
      this.permissionRequestPromise = null
      if (this.permission !== 'default') {
        this.removeAutoPermissionRequestListeners()
      }
    }
  }

  async initAudio() {
    try {

      const AudioContextClass =
        window.AudioContext || window.webkitAudioContext
      if (!AudioContextClass) {
        console.debug('Browser does not support Web Audio API')
        return
      }

      this.audioContext = new AudioContextClass()
      this.watchAudioUnlock()

      await this.loadAudioFile('default', DEFAULT_NOTIFICATION_SOUND_URL)
      if (!this.audioBuffers.has('default')) {
        this._synthBuffer = this._createSynthNotificationBuffer()
      }

      await this.loadCustomSoundFromStorage()

      console.debug('Audio system initialized')
    } catch (error) {
      console.warn('Audio system initialization failed:', error)

      this.config.soundEnabled = false
    }
  }

  // R1035: a context the browser keeps locked is unlocked by the first click, key press or touch on
  // the page: these handlers resume it and go away once it runs. When it stops running later
  // (Safari interrupts it when another app takes the audio) they are put back, so the next touch
  // unlocks it again.
  watchAudioUnlock() {
    const ctx = this.audioContext
    if (!ctx) return
    if (!this.audioStateWatched && typeof ctx.addEventListener === 'function') {
      this.audioStateWatched = true
      ctx.addEventListener('statechange', () => {
        if (ctx.state === 'running') this.removeAudioUnlock()
        else this.bindAudioUnlock()
      })
    }
    if (ctx.state !== 'running') this.bindAudioUnlock()
  }

  bindAudioUnlock() {
    if (this.audioUnlockHandler || !this.audioContext) return
    this.audioUnlockHandler = () => {
      this.unlockAudio()
    }
    for (const type of AUDIO_UNLOCK_EVENTS) {
      document.addEventListener(type, this.audioUnlockHandler, AUDIO_UNLOCK_LISTENER_OPTIONS)
    }
  }

  removeAudioUnlock() {
    const handler = this.audioUnlockHandler
    if (!handler) return
    this.audioUnlockHandler = null
    for (const type of AUDIO_UNLOCK_EVENTS) {
      document.removeEventListener(type, handler, AUDIO_UNLOCK_LISTENER_OPTIONS)
    }
  }

  // Resume inside the gesture. A gesture the browser does not count (Escape) leaves the context
  // locked and the handlers in place for the next one.
  async unlockAudio() {
    const ctx = this.audioContext
    if (!ctx) return false
    if (ctx.state !== 'running') {
      try {
        await ctx.resume()
      } catch (_e) {
        return false
      }
    }
    if (ctx.state !== 'running') return false
    this.removeAudioUnlock()
    return true
  }

  // R1035: resume a context that is not running and say whether it runs, but wait for no more than
  // AUDIO_RESUME_WAIT_MS. A context the browser keeps locked never answers resume(): a sound that
  // awaited it was held until the first click and then played, late, together with every sound
  // held behind it. A sound that cannot play now is given up (the person is told of the request in
  // other ways); the first gesture unlocks the context for the ones after it (watchAudioUnlock).
  async _awaitAudioRunning() {
    const ctx = this.audioContext
    if (ctx.state === 'running') return true
    let timer = null
    const waited = new Promise(resolve => {
      timer = setTimeout(resolve, AUDIO_RESUME_WAIT_MS)
    })
    try {
      await Promise.race([ctx.resume(), waited])
    } finally {
      clearTimeout(timer)
    }
    return ctx.state === 'running'
  }

  hasCustomSound() {
    try {
      const raw = localStorage.getItem(CUSTOM_SOUND_LS_KEY)
      return Boolean(raw)
    } catch (e) {
      return false
    }
  }

  getCustomSoundMeta() {
    try {
      const raw = localStorage.getItem(CUSTOM_SOUND_LS_KEY)
      if (!raw) return null
      const obj = JSON.parse(raw)
      if (!obj || typeof obj !== 'object') return null
      return {
        name: String(obj.name || 'custom'),
        mime: String(obj.mime || ''),
        size: Number(obj.size || 0)
      }
    } catch (e) {
      return null
    }
  }

  async loadCustomSoundFromStorage() {
    if (!this.audioContext) return false
    let raw
    try {
      raw = localStorage.getItem(CUSTOM_SOUND_LS_KEY)
    } catch (e) {

      return false
    }
    if (!raw) {

      this.audioBuffers.delete('custom')
      return false
    }
    let obj
    try {
      obj = JSON.parse(raw)
    } catch (e) {
      console.warn('Custom sound localStorage entry not valid JSON; clearing')
      this.clearCustomSound()
      return false
    }
    if (!obj || typeof obj.dataUri !== 'string') {
      this.clearCustomSound()
      return false
    }
    try {
      const audioBuffer = await this.audioContext.decodeAudioData(customSoundBytes(obj.dataUri))
      this.audioBuffers.set('custom', audioBuffer)
      console.debug(`Custom sound loaded: ${obj.name || '(unnamed)'}`)
      return true
    } catch (error) {

      console.warn('Custom sound decode failed:', error)
      this.audioBuffers.delete('custom')
      return false
    }
  }

  async saveCustomSoundFromFile(file) {
    if (!file || typeof file !== 'object') {
      return { success: false, error: 'no_file' }
    }
    const mime = String(file.type || '').toLowerCase()
    if (
      !CUSTOM_SOUND_ALLOWED_MIMES.includes(mime) &&
      !CUSTOM_SOUND_ALLOWED_EXTENSIONS.includes(customSoundExtension(file.name))
    ) {
      return { success: false, error: 'invalid_mime', mime }
    }
    if (typeof file.size !== 'number' || file.size > CUSTOM_SOUND_MAX_BYTES) {
      return {
        success: false,
        error: 'too_large',
        size: file.size,
        maxBytes: CUSTOM_SOUND_MAX_BYTES
      }
    }

    const dataUri = await new Promise((resolve, reject) => {
      try {
        const fr = new FileReader()
        fr.onload = () => resolve(String(fr.result || ''))
        fr.onerror = () => reject(fr.error || new Error('FileReader error'))
        fr.readAsDataURL(file)
      } catch (e) {
        reject(e)
      }
    }).catch(() => null)
    if (!dataUri || !dataUri.startsWith('data:')) {
      return { success: false, error: 'read_failed' }
    }

    if (this.audioContext) {
      let preflightBuffer = null
      try {
        preflightBuffer = await this.audioContext.decodeAudioData(customSoundBytes(dataUri))
      } catch (e) {
        return { success: false, error: 'decode_failed', detail: String(e && e.message ? e.message : e) }
      }
      if (preflightBuffer.duration > CUSTOM_SOUND_MAX_DURATION_S) {
        return {
          success: false,
          error: 'duration_too_long',
          duration: preflightBuffer.duration,
          maxDuration: CUSTOM_SOUND_MAX_DURATION_S
        }
      }
    }
    const meta = {
      name: String(file.name || 'custom'),
      mime,
      size: Number(file.size || 0),
      uploadedAt: Date.now()
    }
    try {
      localStorage.setItem(
        CUSTOM_SOUND_LS_KEY,
        JSON.stringify({ ...meta, dataUri })
      )
    } catch (e) {
      return { success: false, error: 'storage_failed', detail: e.message }
    }
    const decoded = await this.loadCustomSoundFromStorage()
    if (!decoded) {

      this.clearCustomSound()
      return { success: false, error: 'decode_failed', meta }
    }
    return { success: true, meta }
  }

  clearCustomSound() {
    try {
      localStorage.removeItem(CUSTOM_SOUND_LS_KEY)
    } catch (e) {

    }
    this.audioBuffers.delete('custom')
  }

  async loadAudioFile(name, url) {
    if (!this.audioContext) return false

    try {
      const response = await fetch(url)
      const arrayBuffer = await response.arrayBuffer()
      const audioBuffer = await this.audioContext.decodeAudioData(arrayBuffer)
      this.audioBuffers.set(name, audioBuffer)
      console.debug(`Audio file loaded: ${name}`)
      return true
    } catch (error) {
      console.warn(`Audio file load failed ${name}:`, error)
      return false
    }
  }

  async showNotification(title, message, options = {}) {
    if (!this.config.enabled || !this.config.webEnabled) {
      console.debug('Web notifications disabled')
      return null
    }

    if (!this.isSupported) {
      console.debug('Browser does not support notifications; using fallback')
      this.showFallbackNotification(title, message, { ...options, reason: 'unsupported' })
      return null
    }

    if (typeof window.isSecureContext === 'boolean' && window.isSecureContext === false) {
      // A page opened over plain HTTP from another machine has no Notification API. The fallback
      // gets the event itself, as for every other reason; its translated hint says why the event
      // is only shown in the page.
      this.showFallbackNotification(title, message, { ...options, reason: 'insecure_context' })
      return null
    }

    this.syncPermissionState()
    if (this.permission !== 'granted') {
      console.debug('No system notification permission granted')
      if (this.config.autoRequestPermission) {
        const granted = await this.requestPermission({
          requireUserGesture: !(navigator.userActivation && navigator.userActivation.isActive)
        })
        if (!granted) {
          this.showFallbackNotification(title, message, {
            ...options,
            reason: this.permission === 'denied' ? 'permission_denied' : 'permission_default'
          })
          return null
        }
      } else {
        this.showFallbackNotification(title, message, {
          ...options,
          reason: 'permission_disabled'
        })
        return null
      }
    }

    try {
      const {
        onClick,
        url,
        data: extraData,
        icon,
        badge,
        tag,
        requireInteraction,
        silent,
        ...restOptions
      } = options

      const notificationOptions = {
        body: message,
        icon: icon || this.config.icon,
        tag: tag || 'ai-intervention-agent',
        requireInteraction: requireInteraction || false,
        silent: silent || false,
        data: {
          url: url || window.location.href,
          ...extraData
        },
        ...restOptions
      }
      if (typeof badge === 'string' && badge) {

        notificationOptions.badge = badge
      }

      const notification = await this.showSystemNotification(title, notificationOptions, {
        ...restOptions,
        onClick
      })

      if (!notification) {
        this.showFallbackNotification(title, message, {
          ...options,
          reason: 'system_notification_failed'
        })
        return null
      }

      console.debug('System notification shown:', title)
      return notification
    } catch (error) {
      console.error('Show notification failed:', error)
      this.showFallbackNotification(title, message, {
        ...options,
        reason: 'show_notification_exception'
      })
      return null
    }
  }

  isElectronHost() {
    try {
      return /\bElectron\//i.test(navigator.userAgent)
    } catch (_e) {
      return false
    }
  }

  async showSystemNotification(title, notificationOptions, options = {}) {

    const skipServiceWorkerPath = this.isElectronHost()
    const registration = skipServiceWorkerPath
      ? null
      : await this.registerServiceWorker()
    if (registration && typeof registration.showNotification === 'function') {
      try {
        await registration.showNotification(title, notificationOptions)

        let displayed = true
        try {
          if (typeof registration.getNotifications === 'function') {
            const shown = await registration.getNotifications({
              tag: notificationOptions.tag
            })
            displayed = !!(shown && shown.length > 0)
          }
        } catch (_e) {
          displayed = true
        }
        if (displayed) {
          return {
            close() {}
          }
        }
        console.warn(
          'Service worker notification was silently dropped (likely an embedded webview host); falling back to page Notification'
        )
      } catch (error) {
        console.warn('Failed to show notification via service worker; falling back to page Notification:', error)
      }
    }

    try {
      const notification = new Notification(title, notificationOptions)

      if (this.config.timeout > 0) {
        setTimeout(() => {
          notification.close()
        }, this.config.timeout)
      }

      notification.onclick = () => {
        window.focus()
        notification.close()
        if (options.onClick) {
          options.onClick()
        }
      }

      if (this.config.mobileVibrate && 'vibrate' in navigator) {
        navigator.vibrate([200, 100, 200])
      }

      return notification
    } catch (error) {
      console.error('Page Notification creation failed:', error)
      return null
    }
  }

  async playSound(soundName = null, volume = null, retryCount = 0) {
    if (!this.config.enabled || !this.config.soundEnabled || this.config.soundMute) {
      console.debug('Sound notifications disabled')
      return false
    }

    if (soundName === null || soundName === undefined) {
      soundName = this.audioBuffers.has('custom') ? 'custom' : 'default'
    }

    if (!this.audioContext) {
      console.warn('Audio context not initialized; trying fallback')
      this.recordFallbackEvent('audio', { reason: 'no_audio_context', soundName })
      return this.playSoundFallback(soundName)
    }

    // R1035: 'interrupted' is Safari's word for a context another app has taken the audio from.
    if (this.audioContext.state === 'suspended' || this.audioContext.state === 'interrupted') {
      let running = false
      try {
        running = await this._awaitAudioRunning()
      } catch (error) {
        console.warn('Resume audio context failed:', error)
        this.recordFallbackEvent('audio', {
          reason: 'resume_failed',
          error: error.message,
          soundName
        })
        return this.playSoundFallback(soundName)
      }
      if (!running) {
        // The browser keeps the audio locked until the page is used: this sound is given up (a
        // buffer started now would be held and play at the unlock, long after the request it
        // announces); the first click, key press or touch unlocks the context for the next ones.
        console.debug('Audio is locked until the page is used; this sound is skipped')
        this.recordFallbackEvent('audio', { reason: 'audio_locked', soundName })
        return false
      }
      console.debug('Audio context resumed')
    }

    const audioBuffer = this.audioBuffers.get(soundName)
    if (!audioBuffer) {
      console.warn(`Audio file not found: ${soundName}`)

      if (soundName !== 'default') {
        console.debug('Trying default audio file')
        return this.playSound('default', volume, retryCount)
      }
      this.recordFallbackEvent('audio', { reason: 'buffer_not_found', soundName })
      return this.playSoundFallback(soundName)
    }

    try {
      const source = this.audioContext.createBufferSource()
      const gainNode = this.audioContext.createGain()

      source.buffer = audioBuffer
      source.connect(gainNode)
      gainNode.connect(this.audioContext.destination)

      const finalVolume = volume !== null ? volume : this.config.soundVolume
      gainNode.gain.value = Math.max(0, Math.min(1, finalVolume))

      source.addEventListener('ended', () => {
        console.debug(`Sound playback finished: ${soundName}`)
      })

      source.addEventListener('error', error => {
        console.error('Audio playback error:', error)
        this.recordFallbackEvent('audio', {
          reason: 'playback_error',
          error: error.message,
          soundName
        })
      })

      source.start(0)
      console.debug(`Playing sound: ${soundName}`)
      return true
    } catch (error) {
      console.error('Play sound failed:', error)
      this.recordFallbackEvent('audio', {
        reason: 'playback_failed',
        error: error.message,
        soundName
      })

      if (retryCount < 2) {
        console.debug(`Retry play sound (${retryCount + 1}/2): ${soundName}`)
        await new Promise(resolve => setTimeout(resolve, 500))
        return this.playSound(soundName, volume, retryCount + 1)
      }

      return this.playSoundFallback(soundName)
    }
  }

  _createSynthNotificationBuffer() {
    if (!this.audioContext) return null
    try {
      const sr = this.audioContext.sampleRate
      const dur = 0.22
      const len = Math.ceil(sr * dur)
      const buf = this.audioContext.createBuffer(1, len, sr)
      const ch = buf.getChannelData(0)
      const f1 = 523.25, f2 = 659.25
      for (let i = 0; i < len; i++) {
        const t = i / sr
        const env = Math.exp(-t * 12)
        ch[i] = env * 0.35 * (Math.sin(2 * Math.PI * f1 * t) + 0.6 * Math.sin(2 * Math.PI * f2 * t))
      }
      return buf
    } catch (e) {
      return null
    }
  }

  playSoundFallback(soundName) {
    console.debug(`Using audio fallback: ${soundName}`)

    // R1035: only on a context that is running. A buffer started on one that is not would be held
    // and play at the unlock, long after the event it announced (this used to resume() without
    // waiting and start the buffer at once); the audio element below is the way left there.
    if (this.audioContext && this._synthBuffer && this.audioContext.state === 'running') {
      try {
        const src = this.audioContext.createBufferSource()
        const gain = this.audioContext.createGain()
        src.buffer = this._synthBuffer
        src.connect(gain)
        gain.connect(this.audioContext.destination)
        gain.gain.value = Math.max(0, Math.min(1, this.config.soundVolume))
        src.start(0)
        console.debug('Synth notification sound played successfully')
        return true
      } catch (e) {
        console.warn('Synth notification sound failed:', e)
      }
    }

    try {
      const audio = new Audio(
        soundName === 'default' ? DEFAULT_NOTIFICATION_SOUND_URL : `/sounds/${soundName}.mp3`
      )
      audio.volume = Math.max(0, Math.min(1, this.config.soundVolume))
      const playPromise = audio.play()
      if (playPromise !== undefined) {
        playPromise.catch(() => this.vibrateFallback())
      }
      return true
    } catch (error) {
      return this.vibrateFallback()
    }
  }

  vibrateFallback() {

    if (this.config.mobileVibrate && 'vibrate' in navigator) {
      try {
        navigator.vibrate([200, 100, 200])
        console.debug('Using vibration alert')
        return true
      } catch (error) {
        console.warn('Vibration alert failed:', error)
      }
    }

    console.debug('All audio fallbacks failed')
    return false
  }

  async sendNotification(title, message, options = {}) {
    const results = []

    const promises = []

    if (this.config.webEnabled) {
      const fallbacksBefore = this._fallbackSeq
      promises.push(
        this.showNotification(title, message, options).then(notification => {
          const entry = { type: 'web', success: notification !== null }
          // R1070: when the system notification could not be shown and a fallback spoke during this
          // very call, the answer says why: ``reason`` always, ``hint`` (the translated sentence the
          // fallback showed: permission denied, no HTTPS, ...) when it had one.  A caller that
          // reports the outcome (the "test notification" buttons) can then say what the fallback
          // said instead of "sent".
          const fallback = this._lastFallback
          if (!entry.success && fallback && fallback.seq > fallbacksBefore) {
            entry.reason = fallback.reason
            if (fallback.hint) entry.hint = fallback.hint
          }
          return entry
        })
      )
    }

    if (this.config.soundEnabled) {
      promises.push(
        this.playSound(options.sound).then(soundSuccess => ({
          type: 'sound',
          success: soundSuccess
        }))
      )
    }

    if (promises.length > 0) {
      try {
        const promiseResults = await Promise.all(promises)
        results.push(...promiseResults)
      } catch (error) {
        console.warn('Notification execution error:', error)
      }
    }

    return results
  }

  // R1070: what the "test notification" buttons may tell the person who pressed one.  The answer of
  // ``sendNotification`` says which channels delivered, and it never throws, so a button that said
  // "sent" after awaiting it said so whatever had happened (permission refused, no HTTPS, nothing
  // switched on, a muted sound).  A system notification that was tried and failed is the case the
  // button exists for: it is not "sent", even when the sound played, and the fallback's own
  // sentence (``hint``, '' when it had none) is the reason to show.  With that channel switched off
  // the sound is all there is to test: it counts when it played.
  describeTestResult(results) {
    const list = Array.isArray(results) ? results : []
    const web = list.find(entry => entry && entry.type === 'web')
    if (web) {
      if (web.success === true) return { ok: true, hint: '' }
      return { ok: false, hint: typeof web.hint === 'string' ? web.hint : '' }
    }
    return { ok: list.some(entry => entry && entry.success === true), hint: '' }
  }

  async dispatchEvent(event) {
    try {
      const evt = event && typeof event === 'object' ? event : {}
      const type = String(evt.type || evt.kind || '').trim()

      if (type === 'new_tasks' || type === 'newTasks') {
        return await this.notifyNewTasks(evt)
      }

      if (typeof evt.title === 'string' && typeof evt.message === 'string') {
        return await this.sendNotification(evt.title, evt.message, evt.options || {})
      }

      return null
    } catch (error) {
      console.warn('dispatchEvent failed (falling back):', error)
      return null
    }
  }

  // R831: the words of one new request as a notification says them. A prompt has line breaks and a
  // notification is one block of text, so white space collapses to single spaces. The task list the
  // page polls keeps the first 100 characters of a prompt and says nothing of the rest, so words
  // that long were probably cut by the sender and end in an ellipsis, as the words of a longer text
  // are cut here; both are counted by code point, so a surrogate pair is never split. What is not
  // text, or is only white space, says nothing.
  static summarizeNewTask(raw) {
    const maxChars = 100
    if (typeof raw !== 'string') return ''
    const text = raw.replace(/\s+/g, ' ').trim()
    if (!text) return ''
    const chars = Array.from(text)
    if (chars.length > maxChars) return `${chars.slice(0, maxChars).join('')}…`
    return Array.from(raw).length >= maxChars ? `${text}…` : text
  }

  async notifyNewTasks(event = {}) {
    const countRaw = event && typeof event === 'object' ? event.count : null
    const taskIdsRaw = event && typeof event === 'object' ? event.taskIds : null

    let taskIds = null
    let taskIdCount = 0
    if (Array.isArray(taskIdsRaw)) {
      for (let i = 0; i < taskIdsRaw.length; i += 1) {
        if (!(i in taskIdsRaw)) continue
        const taskId = taskIdsRaw[i]
        if (taskId) {
          if (taskIds === null) taskIds = []
          taskIds.push(taskId)
          taskIdCount += 1
        }
      }
    }
    const count =
      typeof countRaw === 'number' && Number.isFinite(countRaw)
        ? Math.max(0, Math.floor(countRaw))
        : taskIdCount

    if (!count || count <= 0) return null
    if (this.config && this.config.enabled === false) return null
    if (taskIds === null) taskIds = []

    const title =
      typeof event.title === 'string' && event.title ? event.title : 'AI Intervention Agent'
    // One new request says what the AI asked (R831), in the AI's own words: the first of them, as
    // the task list carries them. Several, or one that says nothing, are counted in the page's
    // language, like the in-page hint (``showNewTaskVisualHint``) that the same event raises while
    // the page is in front; English only when the i18n module did not load.
    const summary = count === 1 ? NotificationManager.summarizeNewTask(event.summary) : ''
    const message =
      summary ||
      (count === 1 && taskIdCount === 1
        ? tOrFallback('notify.newTask', { id: taskIds[0] }, `New task added: ${taskIds[0]}`)
        : tOrFallback('page.noContent.newTasks', { count }, `Received ${count} new task(s)`))

    let pageAway = false
    try {
      if (typeof document !== 'undefined') {
        const hidden = document.hidden === true
        const unfocused = typeof document.hasFocus === 'function' && !document.hasFocus()
        pageAway = hidden || unfocused
      }
    } catch (e) {
      pageAway = false
    }

    if (pageAway) {

      try {
        await this.showNotification(title, message, {
          tag: 'aiia-new-tasks',
          requireInteraction: false
        })
      } catch (e) {

      }
    } else {

      try {
        if (typeof window.showNewTaskVisualHint === 'function') {
          window.showNewTaskVisualHint(count)
        } else {

          this.showInPageNotification(title, message, { timeout: 3000 })
        }
      } catch (e) {

      }
    }

    try {
      // R1022: no sound by name, like every other notification: the custom sound when one was
      // uploaded, the built-in one otherwise.  This used to say ``'default'`` and so the sound
      // that Settings calls "Custom sound active" stayed silent for the one notification people
      // wait for.  Asking for ``'default'`` by name still means the built-in sound.
      await this.playSound()
    } catch (e) {

    }

    return { title, message, count, taskIds }
  }

  showFallbackNotification(title, message, options = {}) {

    console.debug(`Fallback notification: ${title} - ${message}`)
    const reason = options && typeof options === 'object' ? options.reason || 'unknown' : 'unknown'

    const reasonHintMap = {
      permission_denied: () => tOrFallback('status.notifFallbackPermDenied'),
      permission_default: () => tOrFallback('status.notifFallbackPermDefault'),
      permission_disabled: () => tOrFallback('status.notifFallbackPermDisabled'),
      unsupported: () => tOrFallback('status.notifFallbackUnsupported'),
      insecure_context: () => tOrFallback('status.notifFallbackInsecure')
    }
    let toastMessage = `${title}: ${message}`
    let reasonHint = ''
    const hintFn = reasonHintMap[reason]
    if (typeof hintFn === 'function') {
      const hint = hintFn()

      if (hint && !hint.startsWith('status.notifFallback')) {
        toastMessage = `${title}: ${message} — ${hint}`
        reasonHint = hint
      }
    }
    this._fallbackSeq += 1
    this._lastFallback = { seq: this._fallbackSeq, reason, hint: reasonHint }

    if (typeof showStatus === 'function') {
      showStatus(toastMessage, 'warning')
    }

    this.flashTitle(title)

    if (!this.isSupported || this.permission === 'denied' || reason === 'insecure_context') {
      this.showInPageNotification(title, message, options)
    }

    console.debug(`%c[notification] ${title}`, 'color: #0084ff; font-weight: bold; font-size: 14px;')
    console.debug(`%c${message}`, 'color: #666; font-size: 12px;')

    this.recordFallbackEvent('notification', {
      title,
      message,
      reason
    })
  }

  clearTitleFlash() {
    if (this._titleFlashInterval !== null) {
      clearInterval(this._titleFlashInterval)
      this._titleFlashInterval = null
    }

    if (this._titleFlashOriginalTitle !== null) {
      document.title = this._titleFlashOriginalTitle
      this._titleFlashOriginalTitle = null
    }
  }

  flashTitle(message) {

    this.clearTitleFlash()
    this._titleFlashOriginalTitle = document.title
    let flashCount = 0
    const maxFlashes = 6

    this._titleFlashInterval = setInterval(() => {
      const originalTitle =
        this._titleFlashOriginalTitle !== null ? this._titleFlashOriginalTitle : document.title
      document.title = flashCount % 2 === 0 ? tOrFallback('notify.titleFlash', { message: message }) : originalTitle
      flashCount++

      if (flashCount >= maxFlashes) {
        this.clearTitleFlash()
      }
    }, 1000)
  }

  updateConfig(newConfig) {
    this.config = { ...this.config, ...newConfig }
    this.syncPermissionState()
    this.bindAutoPermissionRequest()
    console.debug('Notification config updated:', this.config)
  }

  getStatus() {
    return {
      supported: this.isSupported,
      permission: this.permission,
      serviceWorkerRegistered: Boolean(this.serviceWorkerRegistration),
      audioContext: this.audioContext ? this.audioContext.state : 'unavailable',
      config: this.config
    }
  }

  _getInPageNotificationTimeoutMs(options = {}) {
    const rawTimeout = Object.prototype.hasOwnProperty.call(options, 'timeout')
      ? options.timeout
      : this.config.timeout
    const timeout = Number(rawTimeout)
    if (!Number.isFinite(timeout)) {
      return 5000
    }
    return Math.max(0, Math.floor(timeout))
  }

  showInPageNotification(title, message, options = {}) {

    const notification = DOMSecurity.createNotification(title, message)

    notification.style.cssText = `
      position: fixed;
      top: 20px;
      right: 20px;
      background: rgba(30, 30, 40, 0.95);
      border: 1px solid rgba(255, 255, 255, 0.2);
      border-radius: 12px;
      padding: 1rem;
      max-width: 300px;
      z-index: 10000;
      box-shadow: 0 10px 30px rgba(0, 0, 0, 0.3);
      backdrop-filter: blur(10px);
      color: #f5f5f7;
      font-family: inherit;
    `

    const titleEl = notification.querySelector('.in-page-notification-title')
    const messageEl = notification.querySelector('.in-page-notification-message')
    const closeEl = notification.querySelector('.in-page-notification-close')

    titleEl.style.cssText = 'font-weight: 600; margin-bottom: 0.5rem; font-size: 1rem;'
    messageEl.style.cssText =
      'font-size: 0.9rem; line-height: 1.4; color: rgba(245, 245, 247, 0.8);'
    closeEl.style.cssText = `
      position: absolute;
      top: 0.5rem;
      right: 0.5rem;
      background: none;
      border: none;
      color: rgba(245, 245, 247, 0.6);
      cursor: pointer;
      font-size: 1.2rem;
      padding: 0.25rem;
      border-radius: 4px;
      transition: all 0.2s ease;
    `

    document.body.appendChild(notification)

    let closeStarted = false
    let autoCloseTimerId = null

    const closeNotification = () => {
      if (closeStarted) return
      closeStarted = true
      if (autoCloseTimerId !== null) {
        clearTimeout(autoCloseTimerId)
        autoCloseTimerId = null
      }
      notification.style.transform = 'translateX(100%)'
      notification.style.opacity = '0'
      setTimeout(() => {
        if (notification.parentNode) {
          notification.parentNode.removeChild(notification)
        }
      }, 300)
    }

    closeEl.addEventListener('click', closeNotification)

    closeEl.addEventListener('mouseenter', () => {
      closeEl.style.background = 'rgba(255, 255, 255, 0.1)'
      closeEl.style.color = '#f5f5f7'
    })

    closeEl.addEventListener('mouseleave', () => {
      closeEl.style.background = 'none'
      closeEl.style.color = 'rgba(245, 245, 247, 0.6)'
    })

    notification.style.transform = 'translateX(100%)'
    notification.style.transition = 'all 0.3s ease-out'
    setTimeout(() => {
      notification.style.transform = 'translateX(0)'
    }, 10)

    const timeoutMs = this._getInPageNotificationTimeoutMs(options)
    if (timeoutMs > 0) {
      autoCloseTimerId = setTimeout(closeNotification, timeoutMs)
    }

    return notification
  }

  _collectRecentFallbackEvents(events, cutoffTimestamp, maxEvents) {
    if (!Array.isArray(events)) {
      throw new TypeError('fallback events payload is not an array')
    }

    const kept = []
    for (let i = events.length - 1; i >= 0; i -= 1) {
      if (!(i in events)) continue
      const event = events[i]
      if (event.timestamp > cutoffTimestamp && kept.length < maxEvents) {
        kept.push(event)
      }
    }
    kept.reverse()
    return kept
  }

  recordFallbackEvent(type, data) {

    const event = {
      type,
      data,
      timestamp: Date.now(),
      userAgent: navigator.userAgent,
      url: window.location.href
    }

    try {
      const storageKey = 'ai-intervention-fallback-events'
      const events = JSON.parse(localStorage.getItem(storageKey) || '[]')

      const sevenDaysAgo = Date.now() - 7 * 24 * 60 * 60 * 1000
      const validEvents = this._collectRecentFallbackEvents(events, sevenDaysAgo, 49)

      validEvents.push(event)

      localStorage.setItem(storageKey, JSON.stringify(validEvents))

      this.monitorLocalStorageUsage(storageKey)
    } catch (error) {
      console.warn('Cannot record fallback event:', error)

      this.cleanupLocalStorage()
    }

    if (this.config.debug) {
      console.debug('Fallback event recorded:', event)
    }
  }

  monitorLocalStorageUsage(key) {
    try {
      const data = localStorage.getItem(key)
      if (data) {
        const sizeInBytes = new Blob([data]).size
        const sizeInKB = (sizeInBytes / 1024).toFixed(2)

        if (sizeInBytes > 100 * 1024) {

          console.warn(`localStorage event records are large: ${sizeInKB}KB; consider pruning`)
        }

        if (this.config.debug) {
          console.debug(`localStorage event records size: ${sizeInKB}KB`)
        }
      }
    } catch (error) {
      console.warn('Cannot monitor localStorage usage:', error)
    }
  }

  cleanupLocalStorage() {
    try {
      const storageKey = 'ai-intervention-fallback-events'
      const events = JSON.parse(localStorage.getItem(storageKey) || '[]')

      const oneDayAgo = Date.now() - 24 * 60 * 60 * 1000
      const recentEvents = this._collectRecentFallbackEvents(events, oneDayAgo, 20)

      localStorage.setItem(storageKey, JSON.stringify(recentEvents))
      console.debug(`localStorage pruning complete; kept ${recentEvents.length} events`)
    } catch (error) {
      console.error('localStorage pruning failed:', error)

      try {
        localStorage.removeItem('ai-intervention-fallback-events')
        console.debug('localStorage event records cleared')
      } catch (clearError) {
        console.error('Cannot clear localStorage:', clearError)
      }
    }
  }
}

const notificationManager = new NotificationManager()
