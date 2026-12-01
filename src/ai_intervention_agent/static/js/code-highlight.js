;(function () {
  if (typeof Prism === 'undefined' || !Prism || !Prism.hooks) return

  const MAX_CODE_CHARS = 12000

  const COMPONENTS = {
    bash: { aliases: ['sh', 'shell'] },
    c: {},
    cpp: { requires: ['c'] },
    go: {},
    java: {},
    json: { aliases: ['webmanifest'] },
    markdown: { aliases: ['md'] },
    'markup-templating': {},
    php: { requires: ['markup-templating'] },
    python: { aliases: ['py'] },
    ruby: { aliases: ['rb'] },
    rust: {},
    'shell-session': { requires: ['bash'], aliases: ['shellsession', 'sh-session'] },
    sql: {},
    typescript: { aliases: ['ts'] },
    yaml: { aliases: ['yml'] }
  }

  const script = typeof document === 'undefined' ? null : document.currentScript
  const data = (script && script.dataset) || {}
  const version = data.version || ''
  const nonce = (script && script.nonce) || ''
  const base = (data.componentsUrl || '/static/js/prism-components').replace(/\/+$/, '') + '/'

  const componentOf = new Map()
  Object.keys(COMPONENTS).forEach(name => {
    componentOf.set(name, name)
    ;(COMPONENTS[name].aliases || []).forEach(alias => componentOf.set(alias, name))
  })

  const loads = new Map()

  function addScript(name) {
    return new Promise(resolve => {
      const element = document.createElement('script')
      element.async = true
      element.src = base + 'prism-' + name + '.min.js' + (version ? '?v=' + encodeURIComponent(version) : '')
      if (nonce) element.nonce = nonce
      element.onload = () => {
        element.remove()
        resolve(true)
      }
      element.onerror = () => {
        element.remove()
        resolve(false)
      }
      document.head.appendChild(element)
    })
  }

  function load(name) {
    let pending = loads.get(name)
    if (!pending) {
      pending = Promise.all((COMPONENTS[name].requires || []).map(load))
        .then(loaded => (loaded.every(Boolean) ? addScript(name) : false))
        .then(loaded => loaded && Boolean(Prism.languages[name]))
        .catch(() => false)
      loads.set(name, pending)
    }
    return pending
  }

  Prism.hooks.add('before-highlight', env => {
    if (env.code.length > MAX_CODE_CHARS) env.grammar = null
  })

  Prism.hooks.add('complete', env => {
    const name = componentOf.get(env.language)
    if (!name || env.grammar || !env.code || env.code.length > MAX_CODE_CHARS) return
    load(name)
      .then(loaded => {
        if (loaded && Prism.languages[env.language] && env.element.isConnected !== false) {
          Prism.highlightElement(env.element)
        }
      })
      .catch(error => console.debug('code highlight failed:', error))
  })

  Prism.plugins.aiiaCodeHighlight = { maxChars: MAX_CODE_CHARS }
})()
