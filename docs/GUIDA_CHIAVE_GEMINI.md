# Come ottenere la chiave Gemini per KnowledgeBaseAssistant

KnowledgeBaseAssistant usa **Gemini**, l'intelligenza artificiale di Google, per rispondere alle domande sui tuoi documenti. Serve una **chiave API**: un codice personale che autorizza il programma a usare Gemini a tuo nome. Si crea gratis in pochi minuti.

> La stessa guida è dentro il programma: al primo avvio si apre da sola, e si può riaprire da **Impostazioni → Guida passo passo per ottenere la chiave**.

## Cosa ti serve
- Un account Google (lo stesso di Gmail).
- Il programma KnowledgeBaseAssistant già installato.

## 1. Apri Google AI Studio
1. Apri nel browser **https://aistudio.google.com/apikey** (dal programma basta premere «Apri Google AI Studio»).
2. Accedi con il tuo account Google.
3. Solo la prima volta: accetta i termini di servizio spuntando le caselle richieste.

## 2. Crea la chiave
1. Nella pagina **API Keys** premi **«Create API key»** (in italiano «Crea chiave API»).
2. Se ti chiede un progetto, scegli quello proposto oppure **«Create API key in new project»**. Il nome non è importante.
3. Compare la chiave, un codice lungo di lettere e numeri. Premi l'**icona di copia** accanto alla chiave.

## 3. Incollala nel programma
1. Torna in KnowledgeBaseAssistant, al passo **«Incolla»** della guida (oppure in **Impostazioni**).
2. Premi **«Incolla dagli appunti»** (oppure clic nel riquadro e Ctrl+V).
3. Premi **«Verifica e salva»**. Se compare «Tutto pronto!», hai finito: la chiave resta salvata in modo sicuro su questo computer.

## Se qualcosa non va
| Messaggio | Cosa fare |
|---|---|
| «chiave API non valida o rifiutata» | Copia di nuovo la chiave intera con l'icona di copia. Se l'hai appena creata, attendi un minuto. |
| «limite di utilizzo al minuto raggiunto» | Non serve fare nulla: il programma aspetta e riprova da solo. |
| «quota giornaliera gratuita esaurita» | Il programma prova da solo un modello alternativo; se sono esauriti tutti, riprova il giorno dopo o attiva il piano a pagamento. |

## Da sapere
- **Limiti del piano gratuito**: Google concede un numero limitato di domande al minuto e al giorno per ogni modello. Per un uso quotidiano intenso conviene il piano a pagamento, che per questo tipo di uso costa pochi centesimi a domanda.
- **Riservatezza**: con il piano **gratuito** Google può usare le domande e gli estratti dei documenti inviati per migliorare i propri servizi, anche con revisione umana. Con il piano a pagamento no. Se i documenti sono riservati, valuta il piano a pagamento.
- **Sicurezza**: la chiave è personale. Non inviarla per email o chat. Se pensi che qualcuno l'abbia vista, eliminala dalla stessa pagina di AI Studio e creane una nuova.

---

# Facoltativo: riserva gratuita con OpenRouter

Con il piano gratuito Gemini concede poche richieste al giorno per modello. Con una chiave **OpenRouter**, quando Gemini ha finito le richieste (o è sovraccarico) l'assistente passa da solo a modelli gratuiti di altri fornitori.

1. Apri **https://openrouter.ai/settings/keys** (nel programma: **Impostazioni → Configura OpenRouter (guida) → Apri OpenRouter**) e accedi con «Sign in»; va bene anche l'account Google.
2. Premi **«Create API Key»**, scrivi un nome (es. "KBA"), lascia vuoto il limite di credito e conferma.
3. **Copia subito la chiave** (inizia con `sk-or-`): viene mostrata una sola volta.
4. Nel programma premi **«Incolla»** e poi **«Verifica e salva»**. Nelle Impostazioni vedrai quante richieste gratuite restano oggi.

Da sapere:
- I modelli gratuiti consentono **50 richieste al giorno**; acquistando una volta almeno **10 crediti** (circa 10 $) diventano **1000 al giorno**. I modelli gratuiti non consumano i crediti.
- **Riservatezza**: i modelli gratuiti sono offerti da fornitori diversi, alcuni dei quali possono conservare o usare i dati inviati. Le preferenze sono in https://openrouter.ai/settings/privacy.
