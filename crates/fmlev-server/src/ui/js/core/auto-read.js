    // ---- Read from the game without extra clicks ----
    // Once per entity: the open page reads its live values, and a fold with data-load reads its own when it is open.
    const AUTO_READS = {
      "tab-player": () => { loadPlayerWelfare(true); return readMoraleQuietly(); },
      "tab-club": () => clubPageChanges().length || clubMoneyRequest({}),
      "tab-competition": () => competitionPageChanges().length || loadCompetitionPage(),
    };
    const autoReadFor = {};

    function visibleEntity() {
      const tab = [...document.querySelectorAll(".tab-view")].find(el => el.classList.contains("active"));
      const id = { "tab-player": state.activePlayer?.id, "tab-contract": state.activePlayer?.id, "tab-club": state.activeClub?.club_id, "tab-competition": state.activeCompetition?.id }[tab?.id];
      return id > 0 ? { tab, id } : null;
    }

    async function readMoraleQuietly() {
      const id = state.activePlayer.id, data = await requestPlayerMorale("POST", { player_id: id });
      if (state.activePlayer?.id === id && !playerMoraleBusy) { playerMoraleRead = data; renderPlayerMorale(); }
    }

    function autoReadTick() {
      if (document.hidden) return;
      const open = visibleEntity();
      if (!open) return;
      refreshAmountHints(open.tab);
      if (!state.connected) return;
      const { tab, id } = open;
      if (AUTO_READS[tab.id] && autoReadFor[tab.id] !== id) {
        autoReadFor[tab.id] = id;
        // A failed read leaves the fields unavailable; Load from game shows the reason.
        Promise.resolve().then(AUTO_READS[tab.id]).catch(() => {});
      }
      for (const fold of tab.querySelectorAll("details.fold[data-load][open]")) {
        if (fold.dataset.loadedFor === String(id)) continue;
        fold.dataset.loadedFor = String(id);
        for (const name of fold.dataset.load.split(" ")) Promise.resolve().then(() => window[name]()).catch(error => showToast(error.message, "error"));
      }
    }
    function loadPlayerDeals() { return loadClubDeals("player"); }

    // ---- Readable amounts: "£1,500,000" under the field while typing ----
    function amountHint(input) {
      if (input.value === "") return "";
      if (input.dataset.amount === undefined) return formatMoney(readMoneyInput(input, null), { kind: input.dataset.money });
      const amount = parseAmount(input.value);
      return Number.isFinite(amount) ? `£${amount.toLocaleString("en-GB")}` : "Type an amount such as 250k or 1.5m";
    }
    function refreshAmountHint(input) {
      const host = input.closest(".inline-field") || input;
      let hint = host.nextElementSibling;
      if (!hint?.classList.contains("amount-hint")) {
        hint = document.createElement("small");
        hint.className = "amount-hint";
        host.insertAdjacentElement("afterend", hint);
      }
      const text = amountHint(input);
      if (hint.textContent !== text) hint.textContent = text;
    }
    function refreshAmountHints(root) { root.querySelectorAll("input[data-money], input[data-amount]").forEach(refreshAmountHint); }
    function tidyAmount(input) {
      const amount = parseAmount(input.value);
      if (Number.isFinite(amount)) input.value = amount.toLocaleString("en-GB");
    }
    document.addEventListener("toggle", autoReadTick, true);
    window.addEventListener("load", () => setInterval(autoReadTick, 700));
