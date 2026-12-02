import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/chat.dart' as chat_api;
import '../src/rust/api/settings.dart' as settings_api;
import 'api_key_wizard.dart';
import 'openrouter_guide.dart';
import 'widgets.dart';

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key});

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  final _key = TextEditingController();
  final _instructions = TextEditingController();
  final _budget = TextEditingController();
  List<settings_api.ModelOption> _models = [];
  String? _effectiveModel;
  settings_api.OpenRouterStatus? _orStatus;
  List<String> _chain = [];
  chat_api.MemoryStats? _memory;
  bool _busy = false;
  bool _loadedInstructions = false;

  @override
  void initState() {
    super.initState();
    _init();
  }

  Future<void> _init() async {
    final state = context.read<AppState>();
    final s = state.settings;
    _budget.text = '${s?.contextBudget ?? 250000}';
    _instructions.text = await settings_api.getWorkspaceInstructions(
      workspace: state.workspaceId!,
    );
    setState(() => _loadedInstructions = true);
    if (s?.hasApiKey ?? false) await _loadModels();
    await _loadMemory();
    await _loadFallback();
  }

  Future<void> _loadMemory() async {
    final ws = context.read<AppState>().workspaceId;
    if (ws == null) return;
    final m = await chat_api.answerMemoryStats(workspace: ws);
    if (mounted) setState(() => _memory = m);
  }

  Future<void> _loadFallback() async {
    try {
      final st = await settings_api.openrouterStatus();
      final chain = await settings_api.fallbackChain();
      if (mounted) {
        setState(() {
          _orStatus = st;
          _chain = chain;
        });
      }
    } catch (_) {
      // Nessun provider configurato o rete assente: la sezione resta vuota.
    }
  }

  Future<void> _loadModels() async {
    try {
      final models = await settings_api.listModels();
      final eff = await settings_api.effectiveModel();
      if (mounted) {
        setState(() {
          _models = models;
          _effectiveModel = eff;
        });
      }
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    }
  }

  Future<void> _saveKey() async {
    final state = context.read<AppState>();
    setState(() => _busy = true);
    try {
      _models = await settings_api.setApiKey(key: _key.text);
      _key.clear();
      await state.refreshSettings();
      await _loadModels();
      if (mounted) showMessage(context, 'Chiave verificata e salvata');
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final s = state.settings;
    final theme = Theme.of(context);
    return ListView(
      padding: const EdgeInsets.all(24),
      children: [
        Text('Impostazioni', style: theme.textTheme.headlineSmall),
        const SizedBox(height: 24),
        _section(context, 'Modello linguistico (Google Gemini)', [
          Text(
            s?.hasApiKey ?? false
                ? 'Chiave API configurata.'
                : 'Serve una chiave API di Google AI Studio (esiste un piano '
                      'gratuito).',
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              Expanded(
                child: TextField(
                  controller: _key,
                  obscureText: true,
                  decoration: InputDecoration(
                    labelText: s?.hasApiKey ?? false
                        ? 'Sostituisci chiave API'
                        : 'Chiave API',
                    border: const OutlineInputBorder(),
                  ),
                  onSubmitted: (_) => _saveKey(),
                ),
              ),
              const SizedBox(width: 12),
              FilledButton(
                onPressed: _busy ? null : _saveKey,
                child: _busy
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Text('Verifica e salva'),
              ),
              if (s?.hasApiKey ?? false) ...[
                const SizedBox(width: 8),
                TextButton(
                  onPressed: () async {
                    await settings_api.deleteApiKey();
                    await state.refreshSettings();
                    setState(() => _models = []);
                  },
                  child: const Text('Rimuovi'),
                ),
              ],
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            children: [
              FilledButton.tonalIcon(
                onPressed: () async {
                  if (await showApiKeyWizard(context)) await _loadModels();
                },
                icon: const Icon(Icons.school_outlined, size: 18),
                label: const Text('Guida passo passo per ottenere la chiave'),
              ),
              TextButton.icon(
                onPressed: () => launchUrl(Uri.parse(aiStudioKeysUrl)),
                icon: const Icon(Icons.open_in_new, size: 16),
                label: const Text('Apri Google AI Studio'),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Card(
            color: theme.colorScheme.tertiaryContainer,
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Text(
                'Riservatezza: con il piano GRATUITO di Gemini, Google può '
                'usare i contenuti inviati (domande ed estratti dei '
                'documenti) per migliorare i propri prodotti, anche con '
                'revisione umana. Con il piano a pagamento no. Valuta se i '
                'tuoi documenti possono essere inviati prima di usare una '
                'chiave gratuita.',
                style: TextStyle(color: theme.colorScheme.onTertiaryContainer),
              ),
            ),
          ),
          if (_models.isNotEmpty) ...[
            const SizedBox(height: 16),
            DropdownButtonFormField<String?>(
              initialValue: s?.model,
              isExpanded: true,
              decoration: const InputDecoration(
                labelText: 'Modello',
                border: OutlineInputBorder(),
              ),
              items: [
                DropdownMenuItem(
                  value: null,
                  child: Text(
                    'Automatico (consigliato)'
                    '${_effectiveModel != null && s?.model == null ? ' — ${_effectiveModel!.replaceFirst('models/', '')}' : ''}',
                  ),
                ),
                for (final m in _models)
                  DropdownMenuItem(
                    value: m.id,
                    child: Text(
                      '${m.displayName}  (${m.id.replaceFirst('models/', '')}, '
                      'contesto ${formatTokens(m.inputTokenLimit.toInt())})',
                    ),
                  ),
              ],
              onChanged: (v) async {
                await settings_api.setModel(model: v);
                await state.refreshSettings();
                await _loadModels();
              },
            ),
          ],
        ]),
        _section(context, 'Riserva gratuita: OpenRouter (facoltativa)', [
          const Text(
            'Quando Gemini esaurisce le richieste del giorno o è '
            'sovraccarico, l\'assistente passa da solo ai modelli gratuiti di '
            'OpenRouter.',
          ),
          const SizedBox(height: 8),
          if (s?.hasOpenrouterKey ?? false) ...[
            Text(
              _orStatus == null
                  ? 'Chiave OpenRouter configurata.'
                  : 'Chiave configurata · richieste gratuite oggi: '
                        '${_orStatus!.used} usate su ${_orStatus!.limit} '
                        '(ne restano ${_orStatus!.remaining}).',
            ),
            const SizedBox(height: 8),
          ],
          Wrap(
            spacing: 8,
            children: [
              FilledButton.tonalIcon(
                onPressed: () async {
                  if (await showOpenRouterGuide(context)) await _loadFallback();
                },
                icon: const Icon(Icons.school_outlined, size: 18),
                label: Text(
                  s?.hasOpenrouterKey ?? false
                      ? 'Sostituisci chiave OpenRouter'
                      : 'Configura OpenRouter (guida)',
                ),
              ),
              if (s?.hasOpenrouterKey ?? false)
                TextButton(
                  onPressed: () async {
                    await settings_api.deleteOpenrouterKey();
                    await state.refreshSettings();
                    setState(() => _orStatus = null);
                    await _loadFallback();
                  },
                  child: const Text('Rimuovi'),
                ),
            ],
          ),
          if (_chain.isNotEmpty) ...[
            const SizedBox(height: 12),
            Text(
              'Ordine in cui vengono provati i modelli:',
              style: theme.textTheme.labelLarge,
            ),
            for (final (i, m) in _chain.indexed)
              Text('${i + 1}. $m', style: theme.textTheme.bodySmall),
          ],
        ]),
        _section(context, 'Memoria delle risposte', [
          const Text(
            'Quando una conversazione si apre con una domanda uguale o molto '
            'simile a una già fatta, l\'assistente riusa la risposta salvata '
            'senza chiamare il modello (e senza consumare richieste). Le '
            'risposte salvate non valgono più se cambiano i documenti o le '
            'istruzioni. Con 👎 una risposta viene tolta dalla memoria; con '
            '«Rigenera» viene chiesta di nuovo al modello.',
          ),
          const SizedBox(height: 8),
          if (_memory != null)
            Text(
              '${_memory!.answers} risposte salvate '
              '(${_memory!.approved} approvate con 👍) · '
              '${_memory!.reuses} richieste risparmiate.',
            ),
          const SizedBox(height: 8),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: (_memory?.answers ?? 0) == 0
                  ? null
                  : () async {
                      final ok = await confirm(
                        context,
                        title: 'Svuotare la memoria delle risposte?',
                        message:
                            'Le prossime domande verranno chieste di '
                            'nuovo al modello.',
                        action: 'Svuota',
                      );
                      if (!ok) return;
                      await chat_api.clearAnswerMemory(
                        workspace: state.workspaceId!,
                      );
                      await _loadMemory();
                    },
              icon: const Icon(Icons.delete_sweep_outlined, size: 18),
              label: const Text('Svuota memoria'),
            ),
          ),
        ]),
        _section(context, 'Contesto', [
          const Text(
            'Quanti token di documenti inviare al massimo a ogni domanda. '
            'Sopra questo limite il modello riceve solo gli estratti più '
            'pertinenti. Con il piano gratuito un valore più basso aiuta a '
            'restare nelle quote.',
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              SizedBox(
                width: 200,
                child: TextField(
                  controller: _budget,
                  keyboardType: TextInputType.number,
                  decoration: const InputDecoration(
                    labelText: 'Token massimi',
                    border: OutlineInputBorder(),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              OutlinedButton(
                onPressed: () async {
                  final v = int.tryParse(_budget.text.replaceAll('.', ''));
                  if (v == null) return;
                  await settings_api.setContextBudget(tokens: v);
                  await state.refreshSettings();
                  await state.refreshDocuments();
                  if (context.mounted) showMessage(context, 'Salvato');
                },
                child: const Text('Salva'),
              ),
            ],
          ),
        ]),
        _section(context, 'Istruzioni per «${state.workspace?.name ?? ''}»', [
          const Text(
            'Aggiunte alle istruzioni di base: chi usa l\'assistente, '
            'terminologia, cosa privilegiare. Es.: «Gli utenti sono operatori '
            'di magazzino. "DDT" = documento di trasporto.»',
          ),
          const SizedBox(height: 8),
          TextField(
            controller: _instructions,
            enabled: _loadedInstructions,
            minLines: 4,
            maxLines: 12,
            decoration: const InputDecoration(border: OutlineInputBorder()),
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              OutlinedButton(
                onPressed: () async {
                  await settings_api.setWorkspaceInstructions(
                    workspace: state.workspaceId!,
                    instructions: _instructions.text,
                  );
                  if (context.mounted) showMessage(context, 'Salvato');
                },
                child: const Text('Salva istruzioni'),
              ),
              const SizedBox(width: 8),
              TextButton(
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (ctx) => AlertDialog(
                    title: const Text('Istruzioni di base'),
                    content: SizedBox(
                      width: 640,
                      child: SingleChildScrollView(
                        child: SelectableText(
                          settings_api.defaultInstructions(),
                        ),
                      ),
                    ),
                    actions: [
                      TextButton(
                        onPressed: () => Navigator.pop(ctx),
                        child: const Text('Chiudi'),
                      ),
                    ],
                  ),
                ),
                child: const Text('Mostra istruzioni di base'),
              ),
            ],
          ),
        ]),
        _section(context, 'Dati', [
          SelectableText('Cartella dati: ${state.dataDir}'),
        ]),
      ],
    );
  }

  Widget _section(BuildContext context, String title, List<Widget> children) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 32),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 900),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(title, style: Theme.of(context).textTheme.titleLarge),
            const SizedBox(height: 8),
            ...children,
          ],
        ),
      ),
    );
  }
}
