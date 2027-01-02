// Runs in a page of Steam once it is there. Asks Steam which games the account has, in the way that its own pages
// do, and sends the answer to the window. The sign-in itself stays in the browser.
(async () => {
  const quiet = QUIET;
  const renew = RENEW;
  const tell = (what, text) => window.ipc.postMessage(JSON.stringify({games: [what, text, 'WORD']}));
  const post = async (address, fields, more) => {
    const answer = await fetch(address, {method: 'POST', body: new URLSearchParams(fields), ...more});
    return answer.json();
  };
  try {
    const account = Number(window.g_AccountID) || 0;
    if (!account) {
      // Somebody is about to sign in here.
      if (!quiet) return;
      // A sign-in lasts for a day, and Steam's pages renew it like this for as long as the person allowed.
      if (sessionStorage.mediaCenterRenewed) return tell('nobody', '');
      sessionStorage.mediaCenterRenewed = '1';
      const pass = await post(renew, {redir: location.href}, {credentials: 'include'});
      if (!pass.success) return tell('nobody', '');
      await post(pass.login_url, pass, {});
      location.reload();
      return;
    }
    tell('begins', '');
    // Number 1 is the account, and 2 and 3 ask for the titles, and for free games that were played.
    let number = BigInt(account) + 76561197960265728n;
    const message = [8];
    for (; number > 127n; number >>= 7n) message.push(Number(number & 127n) | 128);
    message.push(Number(number), 16, 1, 24, 1);
    const asked = encodeURIComponent(btoa(String.fromCharCode(...message)));
    const answer = await fetch('/um/Player/GetOwnedGames/?input_protobuf_encoded=' + asked);
    if (!answer.ok || answer.headers.get('X-eresult') !== '1') return tell('failed', '');
    const reader = new FileReader();
    reader.onload = () => tell('owned', reader.result.slice(reader.result.indexOf(',') + 1));
    reader.onerror = () => tell('failed', '');
    reader.readAsDataURL(await answer.blob());
  } catch {
    tell('failed', '');
  }
})();
