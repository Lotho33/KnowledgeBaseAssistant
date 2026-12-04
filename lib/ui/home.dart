import 'package:file_selector/file_selector.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import '../src/rust/api/app.dart' as app_api;
import 'api_key_wizard.dart';
import 'chat_page.dart';
import 'documents_page.dart';
import 'first_run.dart';
import 'knowledge_map_page.dart';
import 'openrouter_guide.dart';
import 'settings_page.dart';
import '../theme.dart';
import 'update_dialog.dart';
import 'widgets.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  int _index = 0;

  @override
  void initState() {
    super.initState();
    // Al primo avvio: knowledge base, servizio e domanda di prova.
    WidgetsBinding.instance.addPostFrameCallback((_) => _firstRun());
  }

  Future<void> _firstRun() async {
    final s = context.read<AppState>();
    if (s.firstRunDone && s.hasProvider) return;
    if (s.hasProvider && s.documents.isNotEmpty) {
      await s.setFirstRunDone();
      return;
    }
    final r = await showDialog<FirstRunResult>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => FirstRunWizard(
        hasKnowledgeBase: () => s.documents.isNotEmpty,
        hasService: () => s.hasProvider,
        importKba: () => importKbaFile(ctx, s, replaceEmpty: true),
        connectOpenRouter: () => showOpenRouterGuide(ctx),
        useGemini: () async {
          final ok = await showApiKeyWizard(ctx);
          if (ok) await s.refreshSettings();
          return ok;
        },
      ),
    );
    await s.setFirstRunDone();
    if (!mounted) return;
    final q = r?.question;
    if (q != null && s.hasProvider) {
      setState(() => _index = 0);
      s.askWhenReady(q);
    } else if (!s.hasProvider) {
      setState(() => _index = 3);
    } else if (s.documents.isEmpty) {
      setState(() => _index = 1);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final ws = state.workspaceId;
    final pages = <Widget>[
      ChatPage(key: ValueKey('chat-$ws')),
      const DocumentsPage(),
      KnowledgeMapPage(key: ValueKey('map-$ws')),
      SettingsPage(key: ValueKey('settings-$ws')),
    ];
    final c = Theme.of(context).colorScheme;
    return Scaffold(
      body: Row(
        children: [
          DecoratedBox(
            decoration: BoxDecoration(
              color: c.surfaceContainerLow,
              border: Border(right: BorderSide(color: c.outlineVariant)),
            ),
            child: NavigationRail(
              selectedIndex: _index,
              onDestinationSelected: (i) => setState(() => _index = i),
              labelType: NavigationRailLabelType.all,
              minWidth: 84,
              groupAlignment: -0.85,
              leading: const Padding(
                padding: EdgeInsets.only(top: 14, bottom: 18),
                child: _Logo(),
              ),
              destinations: const [
                NavigationRailDestination(
                  icon: Icon(Icons.chat_bubble_outline_rounded),
                  selectedIcon: Icon(Icons.chat_bubble_rounded),
                  label: Text('Chat'),
                ),
                NavigationRailDestination(
                  icon: Icon(Icons.folder_outlined),
                  selectedIcon: Icon(Icons.folder_rounded),
                  label: Text('Documenti'),
                ),
                NavigationRailDestination(
                  icon: Icon(Icons.account_tree_outlined),
                  selectedIcon: Icon(Icons.account_tree_rounded),
                  label: Text('Mappa'),
                ),
                NavigationRailDestination(
                  icon: Icon(Icons.tune_rounded),
                  selectedIcon: Icon(Icons.tune_rounded),
                  label: Text('Impostazioni'),
                ),
              ],
            ),
          ),
          Expanded(
            child: Column(
              children: [
                const _TopBar(),
                Expanded(
                  child: IndexedStack(index: _index, children: pages),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Logo extends StatelessWidget {
  const _Logo();

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    return Container(
      width: 44,
      height: 44,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [c.primary, Color.lerp(c.primary, c.tertiary, 0.7)!],
        ),
        borderRadius: BorderRadius.circular(14),
        boxShadow: [
          BoxShadow(
            color: c.primary.withValues(alpha: 0.35),
            blurRadius: 12,
            offset: const Offset(0, 4),
          ),
        ],
      ),
      child: Icon(Icons.auto_awesome_rounded, color: c.onPrimary, size: 22),
    );
  }
}

/// Barra superiore: knowledge base corrente, stato del contesto, tema.
class _TopBar extends StatelessWidget {
  const _TopBar();

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final ctx = state.context;
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final dark = theme.brightness == Brightness.dark;
    return Container(
      height: 60,
      padding: const EdgeInsets.symmetric(horizontal: 16),
      decoration: BoxDecoration(
        color: c.surface,
        border: Border(bottom: BorderSide(color: c.outlineVariant)),
      ),
      child: Row(
        children: [
          const _WorkspaceSelector(),
          const Spacer(),
          if (state.update != null) ...[
            FilledButton.tonalIcon(
              onPressed: () => showUpdateDialog(context, state.update!),
              icon: const Icon(Icons.system_update_alt_rounded, size: 18),
              label: Text('Aggiornamento ${state.update!.latest}'),
            ),
            const SizedBox(width: 8),
          ],
          if (ctx != null)
            Tooltip(
              message: ctx.fullContext
                  ? 'I documenti fissati vengono inviati integralmente al '
                        'modello a ogni domanda.'
                  : ctx.openrouter
                  ? 'Con OpenRouter si inviano solo gli estratti più '
                        'pertinenti alla domanda (risposte molto più veloci).'
                  : 'I documenti fissati superano il limite impostato: il '
                        'modello riceverà solo gli estratti più pertinenti.',
              child: _Pill(
                icon: ctx.fullContext
                    ? Icons.check_circle_rounded
                    : Icons.manage_search_rounded,
                iconColor: ctx.fullContext ? Colors.green.shade400 : c.tertiary,
                text:
                    '~${formatTokens(ctx.pinnedTokens.toInt())} / '
                    '${formatTokens(ctx.budget.toInt())} token · '
                    '${ctx.fullContext ? 'contesto completo' : 'ricerca'}'
                    '${ctx.openrouter ? ' (OpenRouter)' : ''}',
              ),
            ),
          const SizedBox(width: 8),
          IconButton(
            tooltip: dark ? 'Tema chiaro' : 'Tema scuro',
            icon: Icon(
              dark ? Icons.light_mode_outlined : Icons.dark_mode_outlined,
            ),
            onPressed: () =>
                state.setThemeMode(dark ? ThemeMode.light : ThemeMode.dark),
          ),
        ],
      ),
    );
  }
}

class _Pill extends StatelessWidget {
  const _Pill({required this.icon, required this.text, this.iconColor});

  final IconData icon;
  final String text;
  final Color? iconColor;

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
      decoration: BoxDecoration(
        color: c.surfaceContainer,
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: c.outlineVariant),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 16, color: iconColor ?? c.onSurfaceVariant),
          const SizedBox(width: 6),
          Text(
            text,
            style: Theme.of(context).textTheme.labelMedium
                ?.copyWith(color: c.onSurfaceVariant),
          ),
        ],
      ),
    );
  }
}

/// Selettore della knowledge base: elenco con numero di documenti e azioni
/// di gestione nello stesso menu.
class _WorkspaceSelector extends StatelessWidget {
  const _WorkspaceSelector();

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final current = state.workspace;
    Widget count(int n, {bool selected = false}) => Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(
        color: selected ? c.primary : c.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(999),
      ),
      child: Text(
        '$n doc.',
        style: theme.textTheme.labelSmall?.copyWith(
          color: selected ? c.onPrimary : c.onSurfaceVariant,
          fontWeight: FontWeight.w600,
        ),
      ),
    );
    return MenuAnchor(
      alignmentOffset: const Offset(0, 6),
      builder: (context, controller, _) => InkWell(
        borderRadius: BorderRadius.circular(kRadius),
        onTap: () => controller.isOpen ? controller.close() : controller.open(),
        child: Container(
          padding: const EdgeInsets.fromLTRB(10, 7, 8, 7),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(kRadius),
            border: Border.all(color: c.outlineVariant),
            color: controller.isOpen ? c.surfaceContainerHigh : null,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 28,
                height: 28,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: c.primaryContainer,
                  borderRadius: BorderRadius.circular(kRadiusS),
                ),
                child: Icon(
                  Icons.inventory_2_rounded,
                  size: 16,
                  color: c.onPrimaryContainer,
                ),
              ),
              const SizedBox(width: 10),
              Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    'Knowledge base',
                    style: theme.textTheme.labelSmall?.copyWith(
                      color: c.onSurfaceVariant,
                    ),
                  ),
                  Text(
                    current?.name ?? '—',
                    style: theme.textTheme.titleSmall?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ],
              ),
              const SizedBox(width: 10),
              if (current != null) count(current.documentCount.toInt()),
              const SizedBox(width: 4),
              Icon(
                controller.isOpen
                    ? Icons.expand_less_rounded
                    : Icons.expand_more_rounded,
                color: c.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
      menuChildren: [
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 6, 12, 6),
          child: Text(
            'LE TUE KNOWLEDGE BASE',
            style: theme.textTheme.labelSmall?.copyWith(
              color: c.onSurfaceVariant,
              letterSpacing: 0.8,
            ),
          ),
        ),
        for (final w in state.workspaces)
          MenuItemButton(
            leadingIcon: Icon(
              w.id == state.workspaceId
                  ? Icons.check_circle_rounded
                  : Icons.circle_outlined,
              size: 18,
              color: w.id == state.workspaceId ? c.primary : c.outline,
            ),
            trailingIcon: count(
              w.documentCount.toInt(),
              selected: w.id == state.workspaceId,
            ),
            onPressed: () => state.selectWorkspace(w.id),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minWidth: 200, maxWidth: 320),
              child: Text(
                w.name,
                overflow: TextOverflow.ellipsis,
                style: w.id == state.workspaceId
                    ? const TextStyle(fontWeight: FontWeight.w600)
                    : null,
              ),
            ),
          ),
        const Divider(height: 12),
        MenuItemButton(
          leadingIcon: const Icon(Icons.add_rounded, size: 18),
          onPressed: () => _onMenu(context, state, 'new'),
          child: const Text('Nuova knowledge base…'),
        ),
        MenuItemButton(
          leadingIcon: const Icon(Icons.edit_outlined, size: 18),
          onPressed: () => _onMenu(context, state, 'rename'),
          child: const Text('Rinomina…'),
        ),
        const Divider(height: 12),
        MenuItemButton(
          leadingIcon: const Icon(Icons.ios_share_rounded, size: 18),
          onPressed: () => _onMenu(context, state, 'export'),
          child: const Text('Esporta questa knowledge base…'),
        ),
        MenuItemButton(
          leadingIcon: const Icon(Icons.download_rounded, size: 18),
          onPressed: () => _onMenu(context, state, 'import'),
          child: const Text('Importa knowledge base…'),
        ),
        MenuItemButton(
          leadingIcon: const Icon(Icons.forum_outlined, size: 18),
          onPressed: () => _onMenu(context, state, 'export_chats'),
          child: const Text('Esporta conversazioni (per il controllo)…'),
        ),
        const Divider(height: 12),
        MenuItemButton(
          leadingIcon: Icon(
            Icons.delete_outline_rounded,
            size: 18,
            color: c.error,
          ),
          onPressed: () => _onMenu(context, state, 'delete'),
          child: Text('Elimina…', style: TextStyle(color: c.error)),
        ),
      ],
    );
  }

  Future<void> _onMenu(BuildContext context, AppState state, String v) async {
    switch (v) {
      case 'new':
        final name = await promptText(
          context,
          title: 'Nuova knowledge base',
          label: 'Nome',
        );
        if (name != null && name.trim().isNotEmpty) {
          await state.createWorkspace(name);
        }
      case 'rename':
        final name = await promptText(
          context,
          title: 'Rinomina knowledge base',
          label: 'Nome',
          initial: state.workspace?.name ?? '',
        );
        if (name != null && name.trim().isNotEmpty) {
          await state.renameWorkspace(name);
        }
      case 'delete':
        final ok = await confirm(
          context,
          title: 'Eliminare «${state.workspace?.name}»?',
          message:
              'Verranno eliminati documenti, conversioni e conversazioni di '
              'questa knowledge base. L\'operazione non si può annullare.',
          action: 'Elimina',
        );
        if (ok) await state.deleteWorkspace();
      case 'export':
        await _export(context, state);
      case 'import':
        await importKbaFile(context, state);
      case 'export_chats':
        await _exportChats(context, state);
    }
  }

  Future<void> _export(BuildContext context, AppState state) async {
    final id = state.workspaceId;
    if (id == null) return;
    final loc = await getSaveLocation(
      suggestedName: app_api.exportFileName(id: id),
      acceptedTypeGroups: const [kbaType],
      confirmButtonText: 'Esporta',
    );
    if (loc == null || !context.mounted) return;
    showMessage(context, 'Esportazione in corso…');
    try {
      final info = await app_api.exportWorkspace(id: id, path: loc.path);
      if (context.mounted) {
        showMessage(
          context,
          'Esportata «${info.name}»: ${info.documents} documenti. '
          'Le conversazioni non sono incluse.',
        );
      }
    } catch (e) {
      if (context.mounted) showMessage(context, errorText(e), error: true);
    }
  }

  Future<void> _exportChats(BuildContext context, AppState state) async {
    final id = state.workspaceId;
    if (id == null) return;
    final last = await app_api.lastChatsExport(id: id);
    if (!context.mounted) return;
    var onlyNew = false;
    if (last != null) {
      final choice = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Esporta conversazioni'),
          content: Text(
            'L\'ultima esportazione è del ${formatDateTime(last)}. '
            'Vuoi esportare solo le conversazioni da allora o tutte?',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('Annulla'),
            ),
            OutlinedButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: const Text('Tutte'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, true),
              child: const Text('Solo le nuove'),
            ),
          ],
        ),
      );
      if (choice == null || !context.mounted) return;
      onlyNew = choice;
    }
    final loc = await getSaveLocation(
      suggestedName: app_api.chatsExportFileName(id: id),
      acceptedTypeGroups: const [
        XTypeGroup(label: 'Archivio zip', extensions: ['zip']),
      ],
      confirmButtonText: 'Esporta',
    );
    if (loc == null || !context.mounted) return;
    try {
      final r = await app_api.exportChats(
        id: id,
        path: loc.path,
        onlyNew: onlyNew,
      );
      if (!context.mounted) return;
      if (r.questions == 0) {
        showMessage(context, 'Nessuna conversazione nuova da esportare');
      } else {
        showMessage(
          context,
          'Esportate ${r.chats} conversazioni (${r.questions} domande). '
          'Manda il file a chi controlla le risposte.',
        );
      }
    } catch (e) {
      if (context.mounted) showMessage(context, errorText(e), error: true);
    }
  }
}

const kbaType = XTypeGroup(label: 'Knowledge base', extensions: ['kba']);

/// Importa un file `.kba` come nuova knowledge base; true se importato.
/// Con [replaceEmpty] (primo avvio) le knowledge base vuote vengono tolte.
Future<bool> importKbaFile(
  BuildContext context,
  AppState state, {
  bool replaceEmpty = false,
}) async {
  final file = await openFile(acceptedTypeGroups: const [kbaType]);
  if (file == null || !context.mounted) return false;
  final app_api.PackageInfo info;
  try {
    info = await app_api.inspectPackage(path: file.path);
  } catch (e) {
    if (context.mounted) showMessage(context, errorText(e), error: true);
    return false;
  }
  if (!context.mounted) return false;
  final name = await promptText(
    context,
    title: 'Importa «${info.name}»',
    label: 'Nome della nuova knowledge base',
    initial: info.name,
    message:
        '${info.documents} documenti, esportata il ${info.exported}. '
        'Verrà creata una nuova knowledge base: i documenti già compilati '
        'restano così, quelli che aggiungerai dopo verranno compilati su '
        'questo computer.',
  );
  if (name == null || !context.mounted) return false;
  var applySettings = false;
  if (info.hasSettings) {
    applySettings = await confirm(
      context,
      title: 'Usare anche le impostazioni di questa knowledge base?',
      message:
          'Il file contiene le impostazioni di chi l\'ha esportata: '
          'servizio usato (Gemini o OpenRouter), modello, limite di '
          'contesto. Le chiavi API non sono incluse e restano le tue.',
      action: 'Usa le impostazioni',
    );
    if (!context.mounted) return false;
  }
  try {
    await state.importWorkspace(
      file.path,
      name,
      applySettings: applySettings,
      replaceEmpty: replaceEmpty,
    );
    if (context.mounted) {
      showMessage(context, 'Knowledge base «$name» importata');
    }
    return true;
  } catch (e) {
    if (context.mounted) showMessage(context, errorText(e), error: true);
    return false;
  }
}
