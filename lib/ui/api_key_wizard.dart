import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/settings.dart' as settings_api;

const aiStudioKeysUrl = 'https://aistudio.google.com/apikey';

/// Apre la procedura guidata per creare e incollare la chiave Gemini.
/// Restituisce true se la chiave è stata salvata.
Future<bool> showApiKeyWizard(BuildContext context) async {
  final state = context.read<AppState>();
  final r = await showDialog<bool>(
    context: context,
    barrierDismissible: false,
    builder: (_) =>
        ChangeNotifierProvider.value(value: state, child: const ApiKeyWizard()),
  );
  return r ?? false;
}

class ApiKeyWizard extends StatefulWidget {
  const ApiKeyWizard({super.key});

  @override
  State<ApiKeyWizard> createState() => _ApiKeyWizardState();
}

class _ApiKeyWizardState extends State<ApiKeyWizard> {
  int _step = 0;
  final _key = TextEditingController();
  bool _checking = false;
  String? _error;
  int? _modelCount;

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text?.trim() ?? '';
    setState(() {
      _key.text = text;
      _error = text.isEmpty
          ? 'Gli appunti sono vuoti: torna su AI Studio e premi l\'icona '
                'di copia accanto alla chiave.'
          : null;
    });
  }

  Future<void> _verify() async {
    final key = _key.text.trim();
    if (key.isEmpty) {
      setState(() => _error = 'Incolla prima la chiave.');
      return;
    }
    if (key.contains(' ') || key.length < 20) {
      setState(
        () => _error =
            'Non sembra una chiave: deve essere un unico codice lungo, senza '
            'spazi. Copiala di nuovo con l\'icona di copia.',
      );
      return;
    }
    setState(() {
      _checking = true;
      _error = null;
    });
    try {
      final models = await settings_api.setApiKey(key: key);
      if (!mounted) return;
      await context.read<AppState>().refreshSettings();
      setState(() {
        _modelCount = models.length;
        _step = 4;
      });
    } catch (e) {
      setState(
        () => _error =
            '${errorText(e)}\n\nControlla di aver copiato la chiave intera. Se '
            'l\'hai appena creata, attendi un minuto e riprova.',
      );
    } finally {
      if (mounted) setState(() => _checking = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Dialog(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 760, maxHeight: 680),
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Icon(Icons.key, color: theme.colorScheme.primary),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Text(
                      'Collega l\'assistente a Google Gemini',
                      style: theme.textTheme.titleLarge,
                    ),
                  ),
                  if (_step < 4)
                    TextButton(
                      onPressed: () => Navigator.pop(context, false),
                      child: const Text('Più tardi'),
                    ),
                ],
              ),
              const SizedBox(height: 16),
              _progress(theme),
              const SizedBox(height: 20),
              Expanded(child: SingleChildScrollView(child: _body(theme))),
              const SizedBox(height: 16),
              _buttons(),
            ],
          ),
        ),
      ),
    );
  }

  Widget _progress(ThemeData theme) {
    const labels = ['Introduzione', 'Accedi', 'Crea la chiave', 'Incolla'];
    return Row(
      children: [
        for (var i = 0; i < labels.length; i++) ...[
          CircleAvatar(
            radius: 13,
            backgroundColor: i <= _step
                ? theme.colorScheme.primary
                : theme.colorScheme.surfaceContainerHighest,
            child: i < _step
                ? Icon(
                    Icons.check,
                    size: 16,
                    color: theme.colorScheme.onPrimary,
                  )
                : Text(
                    '${i + 1}',
                    style: TextStyle(
                      fontSize: 12,
                      color: i <= _step
                          ? theme.colorScheme.onPrimary
                          : theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
          ),
          const SizedBox(width: 6),
          Text(labels[i], style: theme.textTheme.labelMedium),
          if (i < labels.length - 1)
            const Expanded(child: Divider(indent: 8, endIndent: 8)),
        ],
      ],
    );
  }

  Widget _para(String text) =>
      Padding(padding: const EdgeInsets.only(bottom: 10), child: Text(text));

  Widget _point(int n, String text) => Padding(
    padding: const EdgeInsets.only(bottom: 10),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        CircleAvatar(
          radius: 11,
          child: Text('$n', style: const TextStyle(fontSize: 11)),
        ),
        const SizedBox(width: 10),
        Expanded(child: Text(text)),
      ],
    ),
  );

  Widget _note(ThemeData theme, String text, {bool warning = false}) => Card(
    color: warning
        ? theme.colorScheme.tertiaryContainer
        : theme.colorScheme.secondaryContainer,
    child: Padding(
      padding: const EdgeInsets.all(12),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(
            warning ? Icons.privacy_tip_outlined : Icons.lightbulb_outline,
            size: 20,
          ),
          const SizedBox(width: 10),
          Expanded(child: Text(text)),
        ],
      ),
    ),
  );

  Widget _body(ThemeData theme) {
    switch (_step) {
      case 0:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _para(
              'Per rispondere alle domande, l\'assistente usa Gemini, '
              'l\'intelligenza artificiale di Google. Serve una "chiave API": '
              'un codice personale che autorizza questo programma a usare '
              'Gemini a tuo nome.',
            ),
            _para(
              'Si crea gratis in un paio di minuti con un account Google '
              '(lo stesso di Gmail). Ti guidiamo passo per passo.',
            ),
            _note(
              theme,
              'Il piano gratuito ha dei limiti: un certo numero di domande al '
              'minuto e al giorno. Se li raggiungi, l\'assistente aspetta o usa '
              'un modello alternativo da solo.',
            ),
            const SizedBox(height: 8),
            _note(
              theme,
              'Riservatezza: con il piano GRATUITO, Google può usare le domande '
              'e gli estratti dei documenti inviati per migliorare i propri '
              'servizi, anche con revisione umana. Con il piano a pagamento '
              'no. Se i documenti sono riservati, valuta il piano a pagamento.',
              warning: true,
            ),
          ],
        );
      case 1:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _point(
              1,
              'Premi il pulsante qui sotto: si apre nel browser la pagina delle '
              'chiavi di Google AI Studio.',
            ),
            Padding(
              padding: const EdgeInsets.only(left: 32, bottom: 14),
              child: FilledButton.icon(
                onPressed: () => launchUrl(Uri.parse(aiStudioKeysUrl)),
                icon: const Icon(Icons.open_in_new),
                label: const Text('Apri Google AI Studio'),
              ),
            ),
            _point(
              2,
              'Accedi con il tuo account Google (indirizzo Gmail e password). '
              'Se non ne hai uno, la pagina permette di crearlo.',
            ),
            _point(
              3,
              'Solo la prima volta: Google chiede di accettare i termini di '
              'servizio. Spunta le caselle richieste e conferma.',
            ),
            _note(
              theme,
              'Se il browser non si apre, copia questo indirizzo nella barra '
              'degli indirizzi: $aiStudioKeysUrl',
            ),
          ],
        );
      case 2:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _point(
              1,
              'Nella pagina "API Keys" premi il pulsante «Create API key» '
              '(in italiano «Crea chiave API»), di solito in alto a destra.',
            ),
            _point(
              2,
              'Se ti chiede un progetto, scegli quello proposto oppure '
              '«Create API key in new project» / «Crea in un nuovo progetto». '
              'Il nome del progetto non è importante.',
            ),
            _point(
              3,
              'Compare la chiave: un codice lungo di lettere e numeri. Premi '
              'l\'icona di copia (due rettangoli sovrapposti) accanto alla '
              'chiave, oppure il pulsante «Copy».',
            ),
            _note(
              theme,
              'La chiave è personale: non inviarla per email o chat e non '
              'pubblicarla. Se la perdi o pensi che qualcuno l\'abbia vista, '
              'dalla stessa pagina puoi eliminarla e crearne una nuova.',
            ),
          ],
        );
      case 3:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _para(
              'Torna qui e incolla la chiave che hai copiato. Puoi premere '
              '«Incolla dagli appunti» oppure fare clic nel riquadro e premere '
              'Ctrl+V.',
            ),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _key,
                    obscureText: true,
                    autofocus: true,
                    decoration: const InputDecoration(labelText: 'Chiave API'),
                    onSubmitted: (_) => _verify(),
                  ),
                ),
                const SizedBox(width: 12),
                OutlinedButton.icon(
                  onPressed: _paste,
                  icon: const Icon(Icons.content_paste),
                  label: const Text('Incolla dagli appunti'),
                ),
              ],
            ),
            if (_error != null) ...[
              const SizedBox(height: 12),
              Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
            ],
            if (_checking) ...[
              const SizedBox(height: 12),
              const Row(
                children: [
                  SizedBox(
                    width: 16,
                    height: 16,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                  SizedBox(width: 8),
                  Text('Verifico la chiave con Google…'),
                ],
              ),
            ],
          ],
        );
      default:
        return Column(
          children: [
            Icon(
              Icons.check_circle,
              size: 64,
              color: theme.colorScheme.primary,
            ),
            const SizedBox(height: 12),
            Text('Tutto pronto!', style: theme.textTheme.headlineSmall),
            const SizedBox(height: 8),
            Text(
              'La chiave funziona (${_modelCount ?? 0} modelli disponibili) ed è '
              'salvata in modo sicuro su questo computer. Non dovrai più '
              'inserirla.',
              textAlign: TextAlign.center,
            ),
          ],
        );
    }
  }

  Widget _buttons() {
    if (_step == 4) {
      return Align(
        alignment: Alignment.centerRight,
        child: FilledButton(
          onPressed: () => Navigator.pop(context, true),
          child: const Text('Inizia a usare l\'assistente'),
        ),
      );
    }
    return Row(
      children: [
        if (_step > 0)
          TextButton.icon(
            onPressed: _checking ? null : () => setState(() => _step--),
            icon: const Icon(Icons.arrow_back),
            label: const Text('Indietro'),
          ),
        const Spacer(),
        if (_step < 3)
          FilledButton.icon(
            onPressed: () => setState(() => _step++),
            icon: const Icon(Icons.arrow_forward),
            label: Text(switch (_step) {
              0 => 'Iniziamo',
              1 => 'Ho effettuato l\'accesso',
              _ => 'Ho copiato la chiave',
            }),
          )
        else
          FilledButton.icon(
            onPressed: _checking ? null : _verify,
            icon: const Icon(Icons.verified_outlined),
            label: const Text('Verifica e salva'),
          ),
      ],
    );
  }
}
