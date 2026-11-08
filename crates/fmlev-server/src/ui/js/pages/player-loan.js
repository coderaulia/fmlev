    let playerLoanRead = null;
    let playerLoanRequest = null;

    function renderPlayerLoan(message) {
      const input = document.getElementById("player-loan-end");
      const button = document.getElementById("player-loan-apply");
      const status = document.getElementById("player-loan-status");
      const current = playerLoanRead?.player_id === state.activePlayer?.id ? playerLoanRead : null;
      const loan = current?.loan;
      const enabled = state.connected && !!loan && !playerLoanRequest;
      if (input) { input.disabled = !enabled; input.value = dobToInput(loan?.end); }
      if (button) button.disabled = !enabled;
      if (status) status.innerText = message || (loan
        ? `Active loan at club #${loan.borrowing_club_id}. Current end ${dobToInput(loan.end)}.`
        : current ? "This player has no active loan." : "Read the selected player's loan.");
    }

    function clearPlayerLoan() {
      playerLoanRead = null;
      renderPlayerLoan();
    }

    async function requestPlayerLoan(method, body) {
      const res = await fetch("/api/player/loan", {
        method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body)
      });
      const data = await readJson(res);
      if (!res.ok) throw new Error(data.message || "Active loan request failed");
      if (data.player_id !== body.player_id || !(data.player_uid > 0)) throw new Error("Invalid player loan response");
      return data;
    }

    async function loadPlayerLoan() {
      const id = state.activePlayer?.id;
      if (!state.connected || !id || playerLoanRequest) return false;
      const player = state.activePlayer;
      playerLoanRequest = player;
      clearPlayerLoan();
      let message;
      try {
        const data = await requestPlayerLoan("POST", { player_id: id });
        if (!state.connected || state.activePlayer !== player) return false;
        playerLoanRead = data;
        return true;
      } catch (error) {
        message = `Unavailable: ${error.message}`;
        return false;
      } finally {
        playerLoanRequest = null;
        renderPlayerLoan(state.activePlayer === player ? message : undefined);
      }
    }

    async function schedulePlayerLoanReturn() {
      const current = playerLoanRead;
      const player = state.activePlayer;
      if (!state.connected || !current?.loan || current.player_id !== player?.id || playerLoanRequest) return false;
      const value = document.getElementById("player-loan-end")?.value;
      const end = isoToYearDay(value);
      if (!end || value <= dobToInput(current.today) || value >= dobToInput(current.loan.end)) {
        showToast("Choose a date after today and before the current loan end.", "warning");
        return false;
      }
      if (typeof confirm === "function" && !confirm(`Schedule ${player.name}'s loan to end on ${value}?`)) return false;
      playerLoanRequest = player;
      renderPlayerLoan();
      let message;
      try {
        const data = await requestPlayerLoan("PUT", {
          player_id: current.player_id, player_uid: current.player_uid, expected: current.loan, end
        });
        if (state.connected && state.activePlayer === player) {
          playerLoanRead = data;
          message = `Loan end set to ${dobToInput(data.loan.end)}. Advance FM26 to process the return.`;
        }
        return true;
      } catch (error) {
        if (state.activePlayer === player) playerLoanRead = null;
        message = error.message;
        return false;
      } finally {
        playerLoanRequest = null;
        renderPlayerLoan(state.activePlayer === player ? message : undefined);
      }
    }
