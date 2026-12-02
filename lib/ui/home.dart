import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import 'api_key_wizard.dart';
import 'chat_page.dart';
import 'documents_page.dart';
import 'knowledge_map_page.dart';
import 'settings_page.dart';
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
    // Al primo avvio guida l'utente: prima la chiave, poi i documenti.
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      final s = context.read<AppState>();
      if (s.settings?.hasApiKey == false) {
        final saved = await showApiKeyWizard(context);
        if (!saved && mounted) setState(() => _index = 3);
      }
      if (mounted && s.documents.isEmpty && (s.settings?.hasApiKey ?? false)) {
        setState(() => _index = 1);
      }
    });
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
    return Scaffold(
      body: Row(
        children: [
          NavigationRail(
            selectedIndex: _index,
            onDestinationSelected: (i) => setState(() => _index = i),
            labelType: NavigationRailLabelType.all,
            leading: const Padding(
              padding: EdgeInsets.symmetric(vertical: 12),
              child: _Logo(),
            ),
            destinations: const [
              NavigationRailDestination(
                icon: Icon(Icons.chat_bubble_outline),
                selectedIcon: Icon(Icons.chat_bubble),
                label: Text('Chat'),
              ),
              NavigationRailDestination(
                icon: Icon(Icons.folder_outlined),
                selectedIcon: Icon(Icons.folder),
                label: Text('Documenti'),
              ),
              NavigationRailDestination(
                icon: Icon(Icons.account_tree_outlined),
                selectedIcon: Icon(Icons.account_tree),
                label: Text('Mappa'),
              ),
              NavigationRailDestination(
                icon: Icon(Icons.settings_outlined),
                selectedIcon: Icon(Icons.settings),
                label: Text('Impostazioni'),
              ),
            ],
          ),
          const VerticalDivider(width: 1),
          Expanded(
            child: Column(
              children: [
                const _TopBar(),
                const Divider(height: 1),
                Expanded(child: IndexedStack(index: _index, children: pages)),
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
        color: c.primaryContainer,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Text(
        'KBA',
        style: TextStyle(
          fontWeight: FontWeight.w800,
          color: c.onPrimaryContainer,
          fontSize: 13,
        ),
      ),
    );
  }
}

/// Barra superiore: workspace corrente e stato del contesto.
class _TopBar extends StatelessWidget {
  const _TopBar();

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final ctx = state.context;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
      child: Row(
        children: [
          const Icon(Icons.inventory_2_outlined, size: 20),
          const SizedBox(width: 8),
          DropdownButton<String>(
            value: state.workspaceId,
            underline: const SizedBox(),
            items: [
              for (final w in state.workspaces)
                DropdownMenuItem(
                  value: w.id,
                  child: Text('${w.name}  (${w.documentCount} doc.)'),
                ),
            ],
            onChanged: (id) => id == null ? null : state.selectWorkspace(id),
          ),
          PopupMenuButton<String>(
            tooltip: 'Gestisci knowledge base',
            icon: const Icon(Icons.more_vert),
            onSelected: (v) => _onMenu(context, state, v),
            itemBuilder: (_) => const [
              PopupMenuItem(value: 'new', child: Text('Nuova knowledge base…')),
              PopupMenuItem(value: 'rename', child: Text('Rinomina…')),
              PopupMenuItem(value: 'delete', child: Text('Elimina…')),
            ],
          ),
          const Spacer(),
          if (ctx != null)
            Tooltip(
              message: ctx.fullContext
                  ? 'I documenti fissati vengono inviati integralmente al '
                        'modello a ogni domanda.'
                  : 'I documenti fissati superano il limite impostato: il '
                        'modello riceverà solo gli estratti più pertinenti.',
              child: Chip(
                avatar: Icon(
                  ctx.fullContext ? Icons.check_circle : Icons.manage_search,
                  size: 18,
                ),
                label: Text(
                  'Contesto ~${formatTokens(ctx.pinnedTokens.toInt())} / '
                  '${formatTokens(ctx.budget.toInt())} token · '
                  '${ctx.fullContext ? 'completo' : 'ricerca'}',
                ),
              ),
            ),
        ],
      ),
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
    }
  }
}
