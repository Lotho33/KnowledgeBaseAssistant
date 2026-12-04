import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/chat.dart' as chat_api;
import '../src/rust/api/compile.dart' as compile_api;
import '../src/rust/api/settings.dart' as settings_api;
import '../src/rust/api/update.dart' as update_api;
import 'api_key_wizard.dart';
import 'openrouter_guide.dart';
import 'update_dialog.dart';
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
    final narrow = MediaQuery.sizeOf(context).width < 700;
    final left = <Widget>[
      _section(context, 'Aspetto', icon: Icons.palette_outlined, [
        const Text('Tema dell\'interfaccia.'),
        const SizedBox(height: 12),
        AdaptiveChoice<ThemeMode>(
          minWideWidth: 420,
          options: const [
            (ThemeMode.dark, 'Scuro', Icons.dark_mode_outlined),
            (ThemeMode.light, 'Chiaro', Icons.light_mode_outlined),
            (
              ThemeMode.system,
              'Come il sistema',
              Icons.brightness_auto_outlined,
            ),
          ],
          selected: state.themeMode,
          onChanged: state.setThemeMode,
        ),
      ]),
      _section(
        context,
        'Modello linguistico (Google Gemini)',
        icon: Icons.auto_awesome_outlined,
        [
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Usa Gemini'),
            subtitle: Text(
              s?.geminiEnabled ?? true
                  ? 'Risposte e compilazione usano Gemini; OpenRouter resta '
                        'la riserva.'
                  : 'Gemini è disattivato: risposte e compilazione usano solo '
                        'OpenRouter.',
            ),
            value: s?.geminiEnabled ?? true,
            onChanged: (v) async {
              await settings_api.setGeminiEnabled(enabled: v);
              await state.refreshSettings();
              await _loadFallback();
            },
          ),
          if (!(s?.geminiEnabled ?? true) && !(s?.hasOpenrouterKey ?? false))
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(
                'Senza Gemini serve la chiave OpenRouter (sezione sotto).',
                style: TextStyle(color: theme.colorScheme.error),
              ),
            ),
          const SizedBox(height: 4),
          Text(
            s?.hasApiKey ?? false
                ? 'Chiave API configurata.'
                : 'Serve una chiave API di Google AI Studio (esiste un piano '
                      'gratuito).',
          ),
          const SizedBox(height: 8),
          FieldWithActions(
            field: TextField(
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
            actions: [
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
              if (s?.hasApiKey ?? false)
                TextButton(
                  onPressed: () async {
                    await settings_api.deleteApiKey();
                    await state.refreshSettings();
                    setState(() => _models = []);
                  },
                  child: const Text('Rimuovi'),
                ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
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
            LayoutBuilder(
              builder: (context, box) => DropdownMenu<String?>(
                width: box.maxWidth,
                initialSelection: s?.model,
                requestFocusOnTap: false,
                label: const Text('Modello'),
                leadingIcon: const Icon(Icons.auto_awesome_outlined, size: 20),
                menuHeight: 380,
                dropdownMenuEntries: [
                  DropdownMenuEntry(
                    value: null,
                    label:
                        'Automatico (consigliato)'
                        '${_effectiveModel != null && s?.model == null ? ' — ${_effectiveModel!.replaceFirst('models/', '')}' : ''}',
                    leadingIcon: const Icon(Icons.bolt_rounded, size: 18),
                  ),
                  for (final m in _models)
                    DropdownMenuEntry(
                      value: m.id,
                      label: m.displayName,
                      leadingIcon: const Icon(Icons.memory_rounded, size: 18),
                      trailingIcon: Text(
                        '${m.id.replaceFirst('models/', '')} · '
                        '${formatTokens(m.inputTokenLimit.toInt())}',
                        style: Theme.of(context).textTheme.labelSmall,
                      ),
                    ),
                ],
                onSelected: (v) async {
                  await settings_api.setModel(model: v);
                  await state.refreshSettings();
                  await _loadModels();
                },
              ),
            ),
          ],
        ],
      ),
      _section(
        context,
        'Riserva gratuita: OpenRouter (facoltativa)',
        icon: Icons.alt_route_rounded,
        [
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
            runSpacing: 8,
            children: [
              FilledButton.tonalIcon(
                onPressed: () async {
                  if (await showOpenRouterGuide(context)) {
                    await _loadFallback();
                  }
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
        ],
      ),
      _section(
        context,
        'Compilazione della knowledge base',
        icon: Icons.auto_awesome_motion_rounded,
        [
          const Text(
            'I documenti vengono rielaborati in background in una knowledge '
            'base pulita: le pagine dei PDF vengono lette come immagini '
            '(tabelle, schemi, esempi di moduli), il risultato viene '
            'controllato contro il testo originale e ogni documento riceve '
            'una scheda. Scegli con quale servizio farlo: usare OpenRouter '
            'lascia le richieste Gemini libere per le domande.',
          ),
          const SizedBox(height: 12),
          AdaptiveChoice<String>(
            minWideWidth: 640,
            options: const [
              ('gemini', 'Gemini, poi OpenRouter', null),
              ('openrouter', 'OpenRouter, poi Gemini', null),
              ('openrouter_only', 'Solo OpenRouter', null),
            ],
            selected: s?.compileProvider ?? 'gemini',
            onChanged: (v) async {
              await settings_api.setCompileProvider(provider: v);
              await state.refreshSettings();
            },
          ),
          if ((s?.compileProvider ?? 'gemini') != 'gemini' &&
              !(s?.hasOpenrouterKey ?? false))
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(
                'Serve la chiave OpenRouter (sezione sopra).',
                style: TextStyle(color: theme.colorScheme.error),
              ),
            ),
          const SizedBox(height: 12),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: () async {
                final ok = await confirm(
                  context,
                  title: 'Ricompilare tutti i documenti?',
                  message:
                      'Tutti i documenti verranno rielaborati da capo. '
                      'Consuma richieste del provider e può richiedere ore.',
                  action: 'Ricompila',
                );
                if (!ok) return;
                await compile_api.recompileAll(workspace: state.workspaceId!);
                await state.refreshDocuments();
              },
              icon: const Icon(Icons.restart_alt_rounded, size: 18),
              label: const Text('Ricompila tutto'),
            ),
          ),
        ],
      ),
    ];
    final right = <Widget>[
      _section(context, 'Memoria delle risposte', icon: Icons.history_rounded, [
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
      _section(context, 'Contesto', icon: Icons.data_usage_rounded, [
        const Text(
          'Quanti token di documenti inviare al massimo a ogni domanda. '
          'Sopra questo limite il modello riceve solo gli estratti più '
          'pertinenti. Con il piano gratuito un valore più basso aiuta a '
          'restare nelle quote.',
        ),
        const SizedBox(height: 4),
        Text(
          'Il limite si adatta da solo al modello: con OpenRouter si usano '
          'al massimo ~35.000 token (risposte in decine di secondi invece '
          'che in minuti), con Gemini il valore impostato qui.',
          style: theme.textTheme.bodySmall,
        ),
        const SizedBox(height: 8),
        FieldWithActions(
          fieldWidth: 200,
          minWideWidth: 340,
          field: TextField(
            controller: _budget,
            keyboardType: TextInputType.number,
            decoration: const InputDecoration(labelText: 'Token massimi'),
          ),
          actions: [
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
      _section(
        context,
        'Istruzioni per «${state.workspace?.name ?? ''}»',
        icon: Icons.edit_note_rounded,
        [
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
          Wrap(
            spacing: 8,
            runSpacing: 8,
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
              TextButton(
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (ctx) => AlertDialog(
                    title: const Text('Istruzioni di base'),
                    content: SizedBox(
                      width: 640,
                      height: MediaQuery.sizeOf(ctx).height * 0.7,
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
        ],
      ),
      _section(
        context,
        'Versione e aggiornamenti',
        icon: Icons.system_update_alt_rounded,
        [
          Text('Versione installata: ${update_api.appVersion()}'),
          const SizedBox(height: 4),
          Text(
            'All\'avvio l\'app controlla se c\'è una versione nuova e la '
            'segnala in alto. L\'aggiornamento non tocca documenti, '
            'conversazioni e impostazioni.',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: 8),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: () async {
                try {
                  final u = await state.checkForUpdate();
                  if (!context.mounted) return;
                  if (u == null) {
                    showMessage(context, 'Hai già l\'ultima versione');
                  } else {
                    await showUpdateDialog(context, u);
                  }
                } catch (e) {
                  if (context.mounted) {
                    showMessage(context, errorText(e), error: true);
                  }
                }
              },
              icon: const Icon(Icons.refresh_rounded, size: 18),
              label: const Text('Controlla aggiornamenti'),
            ),
          ),
        ],
      ),
      _section(context, 'Dati', icon: Icons.folder_open_rounded, [
        SelectableText('Cartella dati: ${state.dataDir}'),
      ]),
    ];
    return SettingsLayout(
      padding: EdgeInsets.all(narrow ? 12 : 24),
      title: Text('Impostazioni', style: theme.textTheme.headlineSmall),
      left: left,
      right: right,
    );
  }

  Widget _section(
    BuildContext context,
    String title,
    List<Widget> children, {
    IconData? icon,
  }) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: SizedBox(
        width: double.infinity,
        child: Card(
          child: Padding(
            padding: MediaQuery.sizeOf(context).width < 700
                ? const EdgeInsets.fromLTRB(14, 14, 14, 16)
                : const EdgeInsets.fromLTRB(22, 18, 22, 22),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Container(
                      width: 32,
                      height: 32,
                      decoration: BoxDecoration(
                        color: c.primaryContainer,
                        borderRadius: BorderRadius.circular(9),
                      ),
                      child: Icon(
                        icon ?? Icons.settings_outlined,
                        size: 18,
                        color: c.onPrimaryContainer,
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(title, style: theme.textTheme.titleMedium),
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                DefaultTextStyle.merge(
                  style: theme.textTheme.bodyMedium?.copyWith(
                    color: c.onSurface,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: children,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Pagina delle impostazioni: una colonna che occupa tutta la larghezza
/// (fino a 1100 px, centrata), due colonne affiancate sugli schermi larghi.
class SettingsLayout extends StatelessWidget {
  const SettingsLayout({
    super.key,
    required this.title,
    required this.left,
    required this.right,
    this.padding = const EdgeInsets.all(24),
    this.twoColumnsWidth = 1300,
  });

  final Widget title;
  final List<Widget> left;
  final List<Widget> right;
  final EdgeInsets padding;
  final double twoColumnsWidth;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, box) {
        if (box.maxWidth >= twoColumnsWidth) {
          return SingleChildScrollView(
            padding: padding,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                title,
                const SizedBox(height: 24),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: Column(children: left)),
                    const SizedBox(width: 16),
                    Expanded(child: Column(children: right)),
                  ],
                ),
              ],
            ),
          );
        }
        return ListView(
          padding: padding,
          children: [
            Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 1100),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    title,
                    const SizedBox(height: 24),
                    ...left,
                    ...right,
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}
