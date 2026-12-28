// Presses the store's own button for its cart, once the page of a game is there. `STORE` and `ITEM` are filled
// in by the window. Whatever goes wrong, the page stays open and a person can press the button.
(async () => {
  const store = STORE;
  const item = ITEM;
  if (window.mediaCenterAdds) return;
  window.mediaCenterAdds = true;
  const tell = (cart) => window.ipc.postMessage(JSON.stringify({cart}));
  const rest = (time) => new Promise((done) => setTimeout(done, time));
  const seen = (element) => element !== null && element.getClientRects().length > 0;
  async function until(ready, time) {
    for (const end = Date.now() + time; Date.now() < end; await rest(150)) {
      const found = ready();
      if (found) return found;
    }
    return null;
  }

  if (store === 'gog') {
    const add = () => [...document.querySelectorAll('button.cart-button')]
      .find((one) => seen(one) && !one.classList.contains('cart-button--in-cart'));
    const inCart = () => [...document.querySelectorAll('button.cart-button--in-cart')].find(seen);
    if (!await until(() => add() || inCart(), 12000)) return tell('missing');
    if (inCart()) return tell('added');
    if (add().classList.contains('cart-button--owned')) return tell('owned');
    add().click();
    return tell(await until(inCart, 8000) ? 'added' : 'missing');
  }

  if (document.querySelector('#agegate_box, .agegate_birthday_selector, #app_agegate')) return tell('age');
  const added = () => performance.getEntriesByType('resource')
    .some((one) => /\/(AddItemsToCart|addtocart)\b/i.test(one.name) && one.responseEnd > 0);
  const add = () => document.querySelector(`#btn_add_to_cart_${item}`);
  const owned = () => document.querySelector('.game_area_already_owned');
  if (!await until(() => add() || owned(), 8000)) return tell('missing');
  if (owned()) return tell('owned');
  // The button is there before the program that it calls.
  await until(() => document.readyState === 'complete' && typeof window.addToCart === 'function', 8000);
  add().click();
  if (!await until(added, 6000)) return tell('missing');
  await rest(300);
  tell('added');
})();
