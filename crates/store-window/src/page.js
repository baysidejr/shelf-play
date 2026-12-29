// Runs in every page of a store window, in the top frame. The controller reaches the page through
// `mediaCenter`: it moves a frame from one control to the next and tells the window where that is. The window
// then moves the real pointer there and clicks, so that a page sees nothing but an ordinary visitor.
(() => {
  const CONTROLS = 'a[href],button,input:not([type=hidden]),select,textarea,summary,label[for],iframe,' +
    '[role=button],[role=link],[role=checkbox],[role=radio],[role=option],[role=menuitem],[role=tab],' +
    '[contenteditable=true],[tabindex]:not([tabindex="-1"])';
  const TYPED = /^(|text|email|password|search|tel|url|number|date|month)$/;
  const NUDGE = 48;
  const TRIES = 12;
  const tell = (news) => window.ipc.postMessage(JSON.stringify(news));
  // Keys go straight to the window with a word that only this script knows. Nothing that a page can replace
  // may touch it, so this takes the way there before the page runs, and puts the text together itself.
  const post = window.chrome?.webview
    ? window.chrome.webview.postMessage.bind(window.chrome.webview)
    : window.webkit.messageHandlers.ipc.postMessage.bind(window.webkit.messageHandlers.ipc);
  const press = (input) => post('{"press":["' + input + '","WORD"]}');

  let current = null;
  let at = null;
  let ring = null;

  function box(element) {
    const all = element.getBoundingClientRect();
    if (all.width < 2 || all.height < 2) return null;
    const look = getComputedStyle(element);
    if (look.visibility === 'hidden' || look.pointerEvents === 'none') return null;
    return all;
  }

  // Everything that can be chosen, also inside the open parts of web components.
  function controls(root, found = []) {
    for (const element of root.querySelectorAll('*')) {
      if (element.shadowRoot) controls(element.shadowRoot, found);
      if (element.matches(CONTROLS) && !element.disabled && element.getAttribute('aria-hidden') !== 'true') {
        found.push(element);
      }
    }
    return found;
  }

  function on(element, x, y) {
    let top = document.elementFromPoint(x, y);
    while (top && top.shadowRoot) {
      const inner = top.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === top) break;
      top = inner;
    }
    return top !== null && (element === top || element.contains(top) || top.contains(element) && !top.matches('body,html'));
  }

  // The nearest one in a direction. What lies in line counts as nearer than what lies beside it.
  function ranked(direction, from) {
    const down = direction === 'down' || direction === 'up';
    const sign = direction === 'down' || direction === 'right' ? 1 : -1;
    const start = {x: from.left + from.width / 2, y: from.top + from.height / 2};
    const far = down ? innerHeight * 1.5 : innerWidth;
    const result = [];
    for (const element of controls(document)) {
      if (element === current) continue;
      const to = box(element);
      if (!to || current && (element.contains(current) || current.contains(element))) continue;
      const middle = {x: to.left + to.width / 2, y: to.top + to.height / 2};
      const ahead = sign * (down ? middle.y - start.y : middle.x - start.x);
      if (ahead < 4 || ahead > far) continue;
      const gap = down
        ? Math.max(0, to.left - from.right, from.left - to.right)
        : Math.max(0, to.top - from.bottom, from.top - to.bottom);
      if (!down && gap > 40) continue;
      const aside = Math.abs(down ? middle.x - start.x : middle.y - start.y);
      result.push({element, cost: ahead + gap * 2 + aside * 0.2});
    }
    return result.sort((one, other) => one.cost - other.cost).slice(0, TRIES);
  }

  function visible(element) {
    let spot = box(element);
    if (!spot) return null;
    if (spot.top < 0 || spot.bottom > innerHeight) {
      element.scrollIntoView({block: 'center', inline: 'nearest', behavior: 'instant'});
      spot = box(element);
    }
    if (!spot) return null;
    const x = Math.min(Math.max(spot.left + spot.width / 2, 1), innerWidth - 2);
    const y = Math.min(Math.max(spot.top + spot.height / 2, 1), innerHeight - 2);
    return on(element, x, y) ? {x, y} : null;
  }

  function go(x, y) {
    at = {x, y};
    tell({at: [x / innerWidth, y / innerHeight]});
    draw();
  }

  function draw() {
    if (!ring) {
      const host = document.createElement('div');
      host.setAttribute('popover', 'manual');
      host.setAttribute('aria-hidden', 'true');
      host.style.cssText = 'all:initial;position:fixed;pointer-events:none;margin:0;padding:0;border:0;' +
        'background:none;overflow:visible;z-index:2147483647';
      const frame = document.createElement('div');
      frame.style.cssText = 'position:absolute;inset:-5px;border:4px solid #fff;border-radius:8px;' +
        'outline:3px solid #000;box-shadow:inset 0 0 0 2px #000';
      host.attachShadow({mode: 'closed'}).append(frame);
      ring = host;
    }
    const spot = current && current.isConnected ? box(current) : null;
    if (!spot) {
      ring.style.display = 'none';
      return;
    }
    if (!ring.isConnected) document.documentElement.append(ring);
    ring.style.display = 'block';
    ring.style.left = spot.left + 'px';
    ring.style.top = spot.top + 'px';
    ring.style.width = spot.width + 'px';
    ring.style.height = spot.height + 'px';
  }

  // Shows it above dialogs too, which the browser keeps in front of everything else.
  function raise() {
    if (!ring || !ring.showPopover) return;
    try {
      if (ring.matches(':popover-open')) ring.hidePopover();
      ring.showPopover();
    } catch { /* It stays behind a dialog then, and the pointer still shows the place. */ }
  }

  function step(direction) {
    const across = {left: [-1, 0], right: [1, 0], up: [0, -1], down: [0, 1]}[direction];
    let from = current && current.isConnected ? box(current) : null;
    if (from && (from.bottom < 0 || from.top > innerHeight)) from = null;
    if (from && current.tagName === 'IFRAME' && at) {
      // Another site is in there, such as a bank's. Only the pointer can go on.
      const x = at.x + across[0] * NUDGE;
      const y = at.y + across[1] * NUDGE;
      if (x > from.left && x < from.right && y > Math.max(0, from.top) && y < Math.min(innerHeight, from.bottom)) {
        go(x, y);
        return;
      }
    }
    // On a new page the topmost control comes first, wherever it is in the line.
    if (!from) from = at ? new DOMRect(at.x, at.y, 0, 0) : new DOMRect(0, 0, innerWidth, 0);
    const before = {x: scrollX, y: scrollY};
    for (const {element} of ranked(direction, from)) {
      const spot = visible(element);
      if (spot) {
        current = element;
        go(spot.x, spot.y);
        raise();
        return;
      }
      scrollTo({left: before.x, top: before.y, behavior: 'instant'});
    }
    scrollBy({left: across[0] * innerWidth * 0.5, top: across[1] * innerHeight * 0.5, behavior: 'instant'});
    draw();
  }

  function focused() {
    let element = document.activeElement;
    while (element && element.shadowRoot && element.shadowRoot.activeElement) {
      element = element.shadowRoot.activeElement;
    }
    return element;
  }

  function isTyped(element) {
    return element !== null && (element.isContentEditable || element.tagName === 'TEXTAREA' ||
      element.tagName === 'INPUT' && TYPED.test(element.type));
  }

  let list = null;

  const mediaCenter = {
    step,
    // The window clicks, unless this is a list. The system would draw that too small to read from the sofa.
    choose() {
      let element = current;
      if (!element && at) element = document.elementFromPoint(at.x, at.y);
      if (!element || element.tagName !== 'SELECT' || element.multiple) return tell('click');
      list = element;
      tell({list: [[...element.options].map((one) => one.label || one.text), element.selectedIndex]});
    },
    pick(index) {
      if (list && list.isConnected && index !== list.selectedIndex && !list.options[index]?.disabled) {
        list.selectedIndex = index;
        for (const name of ['input', 'change']) list.dispatchEvent(new Event(name, {bubbles: true}));
      }
      list = null;
    },
    // The stick moved the pointer, so the frame has nothing to mark any more.
    pointer(x, y) {
      current = null;
      at = {x: x * innerWidth, y: y * innerHeight};
      draw();
    },
    page(direction) {
      scrollBy({top: direction * innerHeight * 0.8, behavior: 'instant'});
      current = null;
      draw();
    },
    // What the last click opened.
    clicked() {
      const element = focused();
      if (isTyped(element)) {
        element.scrollIntoView({block: 'center', behavior: 'instant'});
        tell('field');
      } else if (element && element.tagName === 'IFRAME') {
        tell('frame');
      }
    },
  };
  Object.defineProperty(window, 'mediaCenter', {value: Object.freeze(mediaCenter)});

  // A remote sends arrow keys. In a text field they belong to the page.
  addEventListener('keydown', (event) => {
    const direction = {ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right'}[event.key];
    if (!event.isTrusted || event.ctrlKey || event.altKey || event.metaKey) return;
    const element = focused();
    if (direction && !isTyped(element)) {
      event.preventDefault();
      event.stopImmediatePropagation();
      step(direction);
    } else if (event.key === 'Enter' && !isTyped(element) && current) {
      event.preventDefault();
      event.stopImmediatePropagation();
      press('ok');
    } else if (event.key === 'BrowserBack' || event.key === 'Escape') {
      press('back');
    }
  }, true);
  addEventListener('scroll', draw, {capture: true, passive: true});
  addEventListener('resize', draw);
  setInterval(draw, 250);
})();
