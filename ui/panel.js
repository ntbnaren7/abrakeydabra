// The panel. It knows nothing about networks or keyboards: it draws the state it
// is given and reports what was clicked. In the app that state comes from the
// Rust engine; in the preview, from preview.js.
//
//   const panel = mountPanel(element, send)
//   panel.update(state)
//
// state: os 'mac' | 'windows', theme 'light' | 'dark', me, peer,
//        link 'nearby'     never connected to anything yet
//             'confirm'    clicked Connect here; do both show the same number?
//             'asking'     done here, waiting for the other computer
//             'asked'      the other computer wants to connect to this one
//             'waiting'    knows its peer, cannot reach it right now
//             'connected',
//        nearby [{ id, name, os }], number (shown on both while pairing),
//        problem (why waiting will not help), error (why connecting failed),
//        known (name of the paired computer, whatever link says),
//        dials (this computer can connect to an address), address (its own),
//        controlling, controlled, capturing, fresh (just paired, not used yet),
//        hotkey, swap, pointer, scroll, login
// send(action, value): switch, connect id, connect-address text, allow, refuse,
//        cancel, forget, permission, set {name: value}, settings-file, log, quit, close,
//        browse true/false (the list of computers is on screen or not)

const SPEEDS = [['Slowest', 0.5], ['Slower', 0.75], ['Normal', 1], ['Faster', 1.5], ['Fastest', 2]]
const deviceIcon = os => icon(os === 'mac' ? 'laptop' : 'desktop')

function mountPanel(root, send) {
  const item = (id, name, words = '') => `<button type="button" class="item" data-id="${id}">${icon(name)}<span data-id="${id}-text">${words}</span></button>`
  const top = (id, words) => `<header><button type="button" class="back" data-id="${id}" aria-label="Back">${icon('caret-left')}</button><h2>${words}</h2></header>`
  const computer = id => `<button type="button" class="device" data-id="${id}"><i data-id="${id}-icon"></i><span><b data-id="${id}-name"></b><small data-id="${id}-text"></small></span><kbd data-id="${id}-key"></kbd></button>`
  const speed = (name, words) => `<div class="row"><label>${words}</label><input type="range" min="0" max="4" step="1" data-id="${name}" aria-label="${words}"><output data-id="${name}-text"></output></div>`
  const notice = id => `<p class="notice" data-id="${id}" role="alert">${icon('warning-circle')}<span></span></p>`

  root.classList.add('panel')
  root.innerHTML = `
    <div class="view home">
      <h2>Keyboard and pointer</h2>
      <div role="group" aria-label="Computers">${computer('me')}${computer('peer')}</div>
      ${notice('problem')}
      <p class="hint" data-id="fresh"></p>
      <hr>${item('open-settings', 'gear-six', 'Settings')}${item('quit', 'power', 'Quit')}
    </div>
    <div class="view permission">
      <h2 data-id="permission-title"></h2>
      <p class="hint" data-id="permission-text"></p>
      <ul data-id="permission-list"><li>${icon('cursor-click')}Accessibility</li><li>${icon('keyboard')}Input Monitoring</li></ul>
      <div class="actions"><button type="button" class="primary" data-id="permission">Open System Settings</button></div>
      <hr>${item('permission-quit', 'power', 'Quit')}
    </div>
    <div class="view nearby">
      ${top('nearby-back', 'Nearby computers')}
      <div class="found" data-id="found"></div>
      <p class="searching" data-id="searching">${icon('spinner-gap')}<span>Open Abrakeydabra on your other computer</span></p>
      ${notice('error')}
      <hr>${item('by-address', 'network')}${item('nearby-quit', 'power', 'Quit')}
    </div>
    <div class="view asking">
      <h2 data-id="ask-title"></h2>
      <p class="hint" data-id="ask-text"></p>
      <output class="number" data-id="number"></output>
      <p class="hint" data-id="ask-note"></p>
      <div class="actions"><button type="button" data-id="no"></button><button type="button" class="primary" data-id="yes">Allow</button></div>
    </div>
    <form class="view address">
      ${top('address-back', 'Connect by address')}
      <p class="hint" data-id="address-text"></p>
      <output class="number" data-id="my-address"></output>
      <input class="field" data-id="address" aria-label="Address of the Mac" placeholder="192.168.1.20" autocomplete="off" spellcheck="false" autocapitalize="off">
      ${notice('address-error')}
      <div class="actions" data-id="address-actions"><button type="submit" class="primary" data-id="address-go">Connect</button></div>
    </form>
    <div class="view settings">
      ${top('settings-back', 'Settings')}
      <h3 data-id="group"></h3>
      <label class="row"><span data-id="swap-text"></span><input type="checkbox" data-id="swap"></label>
      ${speed('pointer', 'Pointer speed')}${speed('scroll', 'Scroll speed')}
      <hr>
      <label class="row"><span data-id="login-text"></span><input type="checkbox" data-id="login"></label>
      <hr>${item('other', 'plus', 'Connect another computer')}${item('forget', 'link-break')}${item('file', 'file-text', 'Open settings file')}${item('log', 'list-magnifying-glass', 'Show log')}
    </div>`

  const el = {}
  root.querySelectorAll('[data-id]').forEach(e => (el[e.dataset.id] = e))
  const text = (id, value) => { if (el[id].textContent !== value) el[id].textContent = value }
  const warn = (id, words) => { el[id].hidden = !words; el[id].querySelector('span').textContent = words || '' }

  let state = {}
  let view = 'home' // what the user opened: home, nearby, address or settings
  let drawnOs = '', drawnFound = '', browsing = false, question = '', forgetting = false

  function go(next) {
    view = next
    forgetting = false
    draw()
    if (next === 'address' && state.dials) el.address.focus({ preventScroll: true })
  }

  function draw() {
    const s = state
    const mac = s.os === 'mac'
    const here = mac ? 'this Mac' : 'this PC'
    const peer = short(s.peer || '')
    const live = s.link === 'connected'
    const pairing = isPairing(s.link)
    const showing = pairing ? 'asking' : !s.capturing && view !== 'settings' ? 'permission' : s.link === 'nearby' && view === 'home' ? 'nearby' : view

    if (drawnOs !== s.os) {
      drawnOs = s.os
      el['me-icon'].innerHTML = deviceIcon(s.os)
      el['peer-icon'].innerHTML = deviceIcon(mac ? 'windows' : 'mac')
    }
    Object.assign(root.dataset, { os: s.os, theme: s.theme })
    for (const e of root.querySelectorAll('.view')) e.hidden = !e.classList.contains(showing)
    if (browsing !== (showing === 'nearby' || showing === 'address')) {
      browsing = !browsing
      send('browse', browsing)
    }

    // The marked computer is the one this keyboard types on.
    text('me-name', mac ? 'This Mac' : 'This PC')
    text('me-text', s.controlled ? `Controlled by ${peer}` : '')
    text('peer-name', peer)
    text('peer-text', !live ? (s.problem ? 'Can’t connect' : 'Not found on this network') : s.controlling ? 'You’re controlling it' : 'Connected')
    el.me.setAttribute('aria-pressed', !s.controlling)
    el.peer.setAttribute('aria-pressed', !!s.controlling)
    el.me.disabled = !(live && s.controlling)
    el.peer.disabled = !(live && !s.controlling)
    el.peer.classList.toggle('away', !live)
    const keys = hotkeyText(s.hotkey, mac)
    text('me-key', el.me.disabled ? '' : keys)
    text('peer-key', el.peer.disabled ? '' : keys)
    warn('problem', s.link === 'waiting' && s.problem)
    el.fresh.hidden = !(s.fresh && live)
    text('fresh', `Switch with a click or ${keys}.`)

    text('permission-title', mac ? 'Permission needed' : 'Starting')
    text('permission-text', mac ? 'To share this keyboard and pointer, turn on Abrakeydabra under:' : 'Connecting to the keyboard and mouse.')
    el['permission-list'].hidden = el.permission.parentNode.hidden = !mac

    const found = s.nearby || []
    const key = JSON.stringify(found)
    if (drawnFound !== key) {
      drawnFound = key
      el.found.replaceChildren(...found.map(device))
    }
    el.searching.hidden = found.length > 0
    warn('error', s.error)
    text('by-address-text', s.dials ? 'Enter an address' : 'Show this Mac’s address')
    el['nearby-back'].hidden = s.link === 'nearby'
    el['nearby-quit'].hidden = s.link !== 'nearby'

    if (question !== s.link) {
      question = s.link
      // The panel may open by itself for this, so a click or key meant for
      // something else must not land on "Allow".
      el.yes.disabled = true
      setTimeout(() => { el.yes.disabled = false }, 700)
    }
    if (pairing) {
      const [title, body, warning, no, yes] = {
        asked: [`Allow ${peer} to connect?`, 'Only if it shows this number too:', `It will be able to control ${here}.`, 'Don’t Allow', 'Allow'],
        confirm: [`Is this number on ${peer}?`, 'Look at its screen and compare:', 'If not, another computer may be posing as it.', 'Cancel', 'It Matches'],
        asking: [s.number ? `Waiting for ${peer}` : `Calling ${peer}`, s.number ? 'Choose Allow there to finish.' : 'This takes a few seconds.', '', 'Cancel', ''],
      }[s.link]
      text('ask-title', title)
      text('ask-text', body)
      text('number', s.number)
      text('ask-note', warning)
      text('no', no)
      text('yes', yes)
      el.number.hidden = !s.number
      el['ask-note'].hidden = !warning
      el.yes.hidden = !yes
    }

    text('address-text', s.dials ? 'On the Mac, choose “Show this Mac’s address” and enter it here.' : 'On the PC, choose “Enter an address” and type:')
    text('my-address', s.address || 'Not on a network')
    el['my-address'].hidden = s.dials
    el.address.hidden = el['address-actions'].hidden = !s.dials
    el['address-go'].disabled = !el.address.value.trim()
    warn('address-error', s.dials && s.error)

    el.forget.hidden = !s.known
    text('forget-text', forgetting ? 'Click again to forget' : `Forget ${short(s.known || '')}`)
    el.forget.classList.toggle('bad', forgetting)
    text('group', `When ${short(s.known || '') || 'the other computer'} controls ${here}`)
    text('swap-text', mac ? 'Swap Command and Ctrl' : 'Swap Ctrl and Command')
    text('login-text', mac ? 'Open at login' : 'Start with Windows')
    el.swap.checked = s.swap
    el.login.checked = s.login
    for (const name of ['pointer', 'scroll']) {
      const near = SPEEDS.reduce((a, b, i) => (Math.abs(b[1] - s[name]) < Math.abs(SPEEDS[a][1] - s[name]) ? i : a), 0)
      el[name].value = near
      el[name].style.setProperty('--at', near / 4)
      // The settings file allows values between the steps.
      text(`${name}-text`, SPEEDS[near][1] === s[name] ? SPEEDS[near][0] : `${s[name]}×`)
    }
  }

  function device({ id, name, os }) {
    const row = document.createElement('div')
    row.className = 'device'
    row.innerHTML = `<i>${deviceIcon(os)}</i><span><b></b><small>${os === 'mac' ? 'Mac' : 'Windows'}</small></span><button type="button">Connect</button>`
    row.querySelector('b').textContent = short(name)
    row.querySelector('button').onclick = () => { view = 'home'; send('connect', id) }
    return row
  }

  el.me.onclick = el.peer.onclick = () => send('switch')
  el.permission.onclick = () => send('permission')
  el.yes.onclick = () => send('allow')
  el.no.onclick = () => send(state.link === 'asking' ? 'cancel' : 'refuse')
  el['open-settings'].onclick = () => go('settings')
  el['settings-back'].onclick = el['nearby-back'].onclick = () => go('home')
  el['by-address'].onclick = () => go('address')
  el['address-back'].onclick = () => go(state.link === 'nearby' ? 'home' : 'nearby')
  el.address.oninput = draw
  root.querySelector('.address').onsubmit = e => {
    e.preventDefault()
    if (el.address.value.trim()) send('connect-address', el.address.value.trim())
  }
  el.other.onclick = () => go('nearby')
  el.forget.onclick = () => {
    if (forgetting) { view = 'home'; send('forget') }
    forgetting = !forgetting
    draw()
  }
  el.quit.onclick = el['permission-quit'].onclick = el['nearby-quit'].onclick = () => send('quit')
  el.file.onclick = () => send('settings-file')
  el.log.onclick = () => send('log')
  for (const name of ['swap', 'login']) el[name].onchange = e => send('set', { [name]: e.target.checked })
  for (const name of ['pointer', 'scroll']) el[name].oninput = e => send('set', { [name]: SPEEDS[e.target.value][1] })

  addEventListener('keydown', e => { if (e.key === 'Escape') send('close') })

  return {
    show: go,
    update(next) {
      const before = state.link
      state = { ...next }
      if (isPairing(before) && !isPairing(state.link)) {
        if (!state.error) view = 'home'
        else if (view === 'home') view = 'nearby' // where the reason is shown
      }
      draw()
    },
  }
}

const isPairing = link => ['confirm', 'asked', 'asking'].includes(link)

function hotkeyText(hotkey, mac) {
  const signs = { ctrl: '⌃', control: '⌃', alt: '⌥', option: '⌥', opt: '⌥', shift: '⇧', cmd: '⌘', win: '⌘', gui: '⌘' }
  const words = { cmd: 'Win', gui: 'Win', option: 'Alt', opt: 'Alt', control: 'Ctrl' }
  const name = k => k[0].toUpperCase() + k.slice(1)
  const parts = hotkey.split('+').map(p => p.trim().toLowerCase())
  return mac ? parts.map(p => signs[p] || ` ${name(p)}`).join('') : parts.map(p => words[p] || name(p)).join('+')
}

/// "MacBook-Air.local" is an address; people want the name.
function short(name) {
  return name.replace(/\.local$/, '')
}
