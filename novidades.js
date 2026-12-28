// Novidades de cada versão: aparecem num modal na primeira abertura depois de atualizar (e em Configurações › Sistema
// › Ver novidades). As notas da release do GitHub saem daqui também.
// A versão mais nova fica em cima. Cada item: "Título curto: o que mudou, do jeito que a pessoa usa"
module.exports = [
    {
        versao: '3.0.3', data: '2026-12-28',
        capa: { titulo: 'Abre de primeira', destaque: 'sem aviso de porta', resumo: 'Abrir o Red Code logo depois de fechar outro (ao atualizar ou trocar de versão) não para mais no aviso de "porta em uso": ele espera a porta liberar e abre sozinho.' },
        cartoes: [
            { tipo: 'correcao', titulo: 'Espera a porta liberar', texto: 'Se o Red Code anterior ainda está fechando, o novo espera até 20 segundos e abre sozinho. Só avisa se outro programa continuar na porta, e diz qual Red Code está aberto para você fechar o certo.', demo: 'abreSemAviso' },
        ],
        itens: [
            'Correção: abrir o Red Code logo depois de fechar outro (ao atualizar ou trocar de versão) não para mais no aviso "A porta 4317 já está em uso"; ele espera até 20 segundos a porta liberar e abre sozinho',
            'Aviso mais claro: se outro Red Code continuar aberto na porta, o aviso diz a versão dele e pede para fechá-lo pela bandeja (Sair)',
            'Limpezas e atualização do Claude Code rodam só no Red Code que abriu de fato (antes, um Red Code parado no aviso também rodava)',
        ],
    },
    {
        versao: '3.0.2', data: '2026-12-28',
        capa: { titulo: 'Modelo novo', destaque: 'em até 10 minutos', resumo: 'Quando o Claude Code se atualiza sozinho, o modelo novo aparece na tela em até 10 minutos, sem precisar reabrir o Red Code nem apertar F5.' },
        cartoes: [
            { tipo: 'correcao', titulo: 'Sem F5 para ver o modelo novo', texto: 'A lista de modelos era relida só a cada 6 horas, então o Opus 5.6 podia demorar para aparecer depois da atualização. Agora ela confere a cada 10 minutos.', demo: 'modelosNovos' },
        ],
        itens: [
            'Correção: depois que o Claude Code se atualiza sozinho, os modelos novos (como o Opus 5.6 e o Sonnet 5.6) aparecem na Nova conversa, na troca de modelo e nas tarefas agendadas em até 10 minutos, sem reabrir o Red Code nem apertar F5',
        ],
    },
    {
        versao: '3.0.1', data: '2026-12-24',
        capa: { titulo: 'Modelos novos', destaque: 'chegam sozinhos', resumo: 'O Claude Code do Red Code agora se atualiza sozinho. Quando a Anthropic lança um modelo, ele aparece aqui sem esperar versão nova do app. Já chegaram o Opus 5.6 e o Sonnet 5.6.' },
        cartoes: [
            { tipo: 'novo', titulo: 'Opus 5.6 e Sonnet 5.6', texto: 'Na Nova conversa, na troca de modelo, na sugestão e nas tarefas agendadas. Os próximos lançamentos entram do mesmo jeito.', demo: 'modelosNovos' },
            { tipo: 'melhoria', titulo: 'Seu padrão acompanha', texto: 'Se o seu modelo padrão era o mais novo da família, ele sobe junto e avisa. Escolheu uma versão anterior de propósito? Ela fica.', demo: 'padraoSobe' },
        ],
        itens: [
            'Modelos novos sozinhos: o Claude Code do Red Code confere o npm ao abrir e a cada 6 h, baixa a versão nova, confere o sha512 e testa antes de trocar. Conversas abertas continuam na versão em que estavam; as novas já usam a nova',
            'Opus 5.6 e Sonnet 5.6 disponíveis na Nova conversa, na troca de modelo da conversa e nas tarefas agendadas',
            'Sugestão de modelo, padrão de quem nunca escolheu, "Continuar em nova conversa" e tarefas agendadas usam sempre o mais novo de cada família',
            'Modelo padrão acompanha o lançamento: se o seu padrão era o mais novo da família, ele sobe junto e um aviso diz qual é o novo',
            'Atualização segura do Claude Code: versão que não passa no teste não é usada nem baixada de novo; ficam no disco só a atual e a anterior; com o npm bloqueado, nada muda',
        ],
    },
    {
        versao: '3.0.0', data: '2026-12-23',
        capa: { titulo: 'Red Code', destaque: '3.0', resumo: 'Reescrito em Rust: um programa de 14 MB no lugar de quase 1 GB, que abre mais rápido e usa menos memória. Suas conversas, contas e preferências vieram junto.' },
        cartoes: [
            { tipo: 'melhoria', titulo: 'Bem mais leve', texto: 'Um exe só, com a janela do próprio Windows (WebView2). A pasta do programa caiu de 706 MB para 14 MB.', demo: 'leve' },
            { tipo: 'novo', titulo: 'Atualizou sem perder nada', texto: 'Conversas, nomes, favoritos, grupos, contas e preferências continuam onde estavam. As sobras da versão antiga saem sozinhas.', demo: 'migrou' },
            { tipo: 'novo', titulo: 'Espaço em disco', texto: 'Em Configurações › Sistema: quanto cada coisa ocupa, o que sai sozinho e o que só sai à mão. Conversas nunca são apagadas.', demo: 'disco' },
        ],
        itens: [
            'Red Code em Rust: um programa só, bem mais leve. A pasta do programa cai de ~1 GB para um exe de 14 MB, abre mais rápido e usa menos memória (a janela agora é o WebView2, que já vem no Windows)',
            'Atualização sem perder nada: quem está na 2.0.x recebe a 3.0.0 pelo botão de atualizar de sempre. Conversas, nomes, favoritos, grupos, contas, preferências e configurações continuam onde estavam; as sobras da versão antiga são apagadas sozinhas depois que a nova abre e o Claude Code está pronto',
            'Claude Code compartilhado: uma cópia só do claude.exe (reaproveitada da versão anterior ou baixada uma vez), em vez de uma por instalação mais as cópias antigas. Se faltar, o Red Code baixa sozinho e explica na conversa',
            'Espaço em disco em Configurações › Sistema: mostra quanto cada coisa ocupa, o que sai sozinho e o que só sai à mão (anexos, cópias de contas apagadas, espelho de servidores, caches). Conversas nunca são apagadas pelo app',
            'Limpeza automática segura: fotos dos autores do Git com mais de 30 dias e originais de conversas movidas entre contas (só quando a cópia está na outra conta) saem sozinhos',
            'Editor: fechar a janela com alteração não salva pergunta antes, também ao sair ou reiniciar o Red Code',
            'Navegador do Claude: continua com as mesmas ferramentas, agora no WebView2. Os logins feitos nele na versão antiga precisam ser refeitos uma vez',
            'Formatar documento (PHP, SQL, Markdown e YAML) roda direto no editor, sem passar pelo servidor',
        ],
    },
    {
        versao: '2.0.3', data: '2026-12-21', itens: [
            'Painel de uso sempre visível: com a Conta padrão e nenhuma outra conta conectada, o painel minimizado ficava vazio e sumia da lateral. Agora a pílula "Conta padrão" aparece e, ao clicar, mostra os limites do plano',
            'Correção: o erro "Cannot read properties of undefined (reading padrao)" ao abrir o app sem contas configuradas não acontece mais',
        ],
    },
    {
        versao: '2.0.2', data: '2026-12-18', itens: [
            'Botão de atualizar na aba Sistema: com versão nova, "Atualizar para …" aparece no próprio boletim, mostra o download e vira "Reiniciar para usar" quando a versão está pronta',
            'Visual "Conversa" respeitado: a visão de alterações no código não abre mais sozinha quando o Claude edita, só para arquivo que você abrir',
            'Correção: para quem tem o Git instalado dentro da pasta do usuário, a leitura do uso das outras contas deixava cópias temporárias de marketplaces de plugin (temp_git_*) acumulando no disco. Ela agora roda numa pasta própria do Red Code, e as sobras antigas são apagadas sozinhas',
        ],
    },
    {
        versao: '2.0.1', data: '2026-12-18', itens: [
            'Painel de uso minimizado sem repetir a conta: a Conta padrão (o login de sempre) não aparece de novo ao lado da conta em uso',
            'Painel de uso minimizado alinhado: com outra conta para mostrar, a conta em uso entra na mesma linha e no mesmo formato, com "em uso" em destaque',
            'Painel de uso não encosta mais no player: o espaço embaixo do player acompanha a altura do painel',
        ],
    },
    {
        versao: '2.0.0', data: '2026-12-08',
        capa: { titulo: 'Red Code', destaque: '2.0', resumo: 'Configurações redesenhadas, uma Nova conversa que aceita prints e sugere a pasta certa, e carregamentos com a cara de cada tela. Prefere o jeito antigo? Ligue o visual Clássico.' },
        cartoes: [
            { tipo: 'novo', titulo: 'Nova conversa com prints', texto: 'Cole, arraste ou anexe prints e arquivos. Pelo que você escreve, o Red Code escolhe a pasta e diz por quê.', demo: 'nova' },
            { tipo: 'melhoria', titulo: 'Configurações de cara nova', texto: 'As 17 abas foram redesenhadas: pré-visualização ao vivo, régua de autonomia, calendário das tarefas, teclado dos atalhos e mais.', demo: 'config' },
            { tipo: 'novo', titulo: 'Visual clássico', texto: 'Em Configurações › Geral › Visual, as telas novas voltam ao jeito anterior quando você quiser.', demo: 'classico' },
        ],
        itens: [
            'Nova conversa: a mensagem fica no centro, com Anexar, pasta, modelo e esforço em chips logo abaixo; Ctrl+Enter começa',
            'Prints e arquivos na conversa nova: cole (Ctrl+V), arraste para a caixa ou use Anexar (até 10, de até 10 MB cada)',
            'Pasta sugerida pelo que você escreve: o Red Code compara o pedido com os assuntos de cada projeto (pastas, arquivos, CLAUDE.md, README e títulos das conversas) e troca a pasta quando uma ganha com folga, com Trocar e Desfazer',
            'Lista de pastas com as sugeridas no topo, os recentes e "Outra pasta…" para escolher no computador',
            'Conta do Claude e identidade do Git sempre à vista ao começar uma conversa; "Cópia isolada" aparece só quando a pasta é um repositório git',
            'Configurações redesenhadas: Geral com pré-visualização ao vivo, Claude Code com régua de autonomia, Perfis em abas com busca, Regras com estado e índice, Skills em lista e detalhe, Conectores agrupados com interruptor, Plugins com menu ···, Hooks em linha do tempo, Agendadas em calendário da semana, Fila em quadro, Worktrees em lista e detalhe, GitHub por branch, Extensões com instalação em 3 passos, Integrações com os passos no lugar, Atalhos com teclado que acende, Sistema com o boletim da versão e Desenvolvedor com estado e cartões',
            'Carregamentos com a cara de cada tela: no lugar do "Carregando…", linhas que se escrevem sozinhas no formato da tela (Configurações, conectores, commits, arquivos, diff e árvore das extensões)',
            'Visual clássico: em Configurações › Geral › Visual, as Configurações, a Nova conversa, os carregamentos e as Novidades voltam ao jeito anterior (a barra lateral continua no seu próprio interruptor, Novo ou Legado)',
            'Editor: diff lado a lado ao abrir um arquivo alterado, e formatação de PHP e SQL',
            'Tela de abertura do app nova, com o passo atual e um fio de progresso',
            'Ícone do Red Code em todas as janelas, na barra de tarefas e no .exe',
            'Comentário enviado durante uma resposta: dá para desistir enquanto o Claude ainda não leu',
            'Capa do player: aparece mesmo quando o app publica o título antes da imagem',
            'Aba Arquivadas completa: mostra as conversas arquivadas de qualquer data e, separadas, as que saíram da lista por ficarem paradas há mais de 7 dias; é só clicar para voltar a elas',
            'Ícone da outra conta sempre visível na lista: com título longo ele não some mais',
            'Correção: trocar a conta do Claude de uma conversa que já passou por outras contas não falha mais com "A outra conta já tem uma cópia desta conversa"',
            'Correção: trocar de aba rápido nas Configurações não mostra mais o conteúdo da aba anterior',
            'Correção: uma conta sem nome não quebra mais o painel de uso',
            'Correção: GitHub e Worktrees sem conversa aberta mostram um aviso claro em vez de um erro técnico',
            'Correção: "Pensando…" não fica mais preso numa conversa que já parou',
        ],
    },
    {
        versao: '1.0.32', data: '2026-12-04',
        // Capa e cartões (opcionais): a janela de novidades mostra isto em destaque e deixa os itens em "Ver todos os ajustes".
        // Cartão: tipo (novo | melhoria | correcao), titulo, texto e demo (aneis | reserva | resposta, definidas no index.html)
        capa: { titulo: 'Seus limites de uso,', destaque: 'numa olhada só', resumo: 'Um anel por conta, tudo carregado já na abertura. Mais algumas melhorias para você não perder tempo.' },
        cartoes: [
            { tipo: 'novo', titulo: 'Um anel por conta', texto: 'Sessão, semanal e por modelo. Fica âmbar a partir de 70% e vermelho a partir de 90%, com o horário em que reinicia.', demo: 'aneis' },
            { tipo: 'novo', titulo: 'Conta reserva', texto: 'Acabou o limite? A conversa passa sozinha para a conta reserva e volta quando o limite renova.', demo: 'reserva' },
            { tipo: 'melhoria', titulo: 'Cada resposta diz quem a gerou', texto: 'Logo e nome da conta do Claude aparecem em cada resposta.', demo: 'resposta' },
        ],
        itens: [
            'Painel de uso com um anel por conta: no modo minimizado, cada conta do Claude aparece como um anel com o maior uso e o nome embaixo, numa linha que ocupa toda a largura da lista. Clique para ver os limites e quando reiniciam. A conta padrão em uso não ganha pílula própria',
            'Painel de uso completo já na abertura: o nome da conta e os anéis das outras contas aparecem juntos e logo, sem esperar (a última leitura fica guardada e as contas são consultadas ao mesmo tempo)',
            'Painel de uso aberto cabe na lista: não passa mais por cima da tela ao lado, o botão de minimizar fica visível e cada limite mostra o nome e o reinício em duas linhas',
            'Conta reserva: a conta Royal 20x pode usar a Claude Teams como plano B quando o limite acaba',
            'Cada resposta mostra o logo e o nome da conta do Claude que a gerou, e o painel de uso lista sempre todas as outras contas conectadas',
        ],
    },
    {
        versao: '1.0.31', data: '2026-12-04', itens: [
            'Perfis mais claros: em Configurações › Perfis, cada perfil é uma linha com a conta do Claude e a identidade do Git para trocar ali mesmo, com uma bolinha âmbar quando falta o login (e o botão Entrar ao lado). Embaixo, as contas e identidades mostram em quais perfis cada uma é usada, para saber o que muda antes de apagar',
            'Nova conta do Claude no Windows sem erro de permissão: criar a conta não falha mais com "EPERM: operation not permitted, symlink" (a cópia das suas configurações agora ignora os links que o Windows só deixa criar como administrador)',
            'Pergunta parada não trava mais a caixa de texto: quando o Claude fica esperando sua resposta e ninguém está trabalhando, o que você escrever passa a valer como a resposta',
            'Pergunta do Claude aparece na hora: o Claude Notifier fica desligado nas conversas do Red Code, que mostram a pergunta sem o atraso de 10 a 30 segundos',
            'Fim do "Pensando…" preso depois do /compact: a saída de comandos como /compact, /model e /clear fecha o turno em vez de a conversa parecer estar pensando',
        ],
    },
    {
        versao: '1.0.30', data: '2026-12-02', itens: [
            'Mais leve parado e minimizado: com a janela minimizada ou na bandeja, as animações e as atualizações da tela param (os avisos de conversa continuam saindo), e com ela aberta a lista só é redesenhada quando algo muda',
            'Conversas atualizadas sem perguntar ao servidor a cada segundo: ele avisa a tela quando o estado muda',
            'Animações dos pets e da tela vazia mais leves, e o vídeo no canto confere com menos frequência quando não há vídeo',
            'Com a janela escondida, os avisos da conversa aberta e das extensões agora aparecem',
        ],
    },
    {
        versao: '1.0.29', data: '2026-11-27', itens: [
            'Servidores remotos (SSH): em Configurações › Código › Servidores remotos, adicione um servidor Linux e clique em Preparar (a senha é pedida uma vez e não fica guardada; o Red Code instala a chave dele e o Claude Code lá). Depois escolha o servidor em Projeto ao começar uma conversa: o Claude roda no servidor, a conversa aparece na lista com o selo 🖧 e o terminal abre lá',
            'Tasks: o painel Agora pode ser minimizado, e o andamento dos processos longos aparece num cartão ao lado das Tasks (clique para abrir o arquivo)',
            'Aba Arquivo na lista: mostra só as conversas arquivadas, todas de uma vez',
            'Menos travamentos: atualizações da lista e do chat não se acumulam mais quando o computador fica lento, e pedidos presos são cancelados sozinhos',
        ],
    },
    {
        versao: '1.0.28', data: '2026-11-26', itens: [
            'Limites de uso mais arrumados: a pílula da sua conta fica alinhada ao chip do perfil e a de outra conta com conversa rodando vai acima dela, mostrando sessão e semanal; o player não fica mais coberto',
            'Tasks: o painel de limites aberto aparece por cima dela, e os cartões usam o nome que você deu à conversa na lista',
        ],
    },
    {
        versao: '1.0.27', data: '2026-11-26', itens: [
            'Tasks agrupada: o botão Grupos junta os cartões pelos grupos da lista de conversas, cada grupo numa moldura com a cor, o ícone e o nome dele',
            'Fala do Claude na Tasks: quando o Claude responde numa conversa, a resposta aparece num balão em cima do cartão dela e some depois de alguns segundos',
            'Conversa concluída na Tasks: o cartão mostra ✓ Concluída por alguns segundos antes de sumir, e o painel Agora ganha a seção Concluídas com o horário (clique para abrir a conversa)',
        ],
    },
    {
        versao: '1.0.26', data: '2026-11-26', itens: [
            'Correção de uma incompatibilidade nas conversas',
        ],
    },
    {
        versao: '1.0.25', data: '2026-11-25', itens: [
            'Sugestão de skills ao lado da caixa de mensagem: enquanto você escreve, as skills que combinam com o texto sobem; passe o mouse para ver os parâmetros, o que a skill faz e o que cada parâmetro faz (da tabela de argumentos do SKILL.md); clique para colocar na mensagem. Dá para minimizar no botão –',
            'Arquivar sozinho: em Configurações › Código, escolha arquivar as conversas sem uso há 1, 2, 3 ou 5 dias. Não mexe nas fixadas, nas de grupo, nas que estão trabalhando ou com pergunta, e desarquivar à mão recomeça a contagem',
            'Abrir o terminal fora: o botão Abrir fora, na barra do terminal, abre a aba numa janela própria do Windows (PowerShell, CMD ou Git Bash na mesma pasta; a aba que acompanha um arquivo continua ao vivo)',
        ],
    },
    {
        versao: '1.0.24', data: '2026-11-23', itens: [
            'Ver o terminal de um comando que espera: quando o comando em segundo plano só vigia um arquivo de andamento (espera aparecer FIM), o clique no mascote abre esse arquivo ao vivo, em vez da saída vazia do comando',
            'Aba de acompanhar mais limpa: não mostra mais o comando gigante digitado e avisa quando o arquivo ainda está vazio',
        ],
    },
    {
        versao: '1.0.23', data: '2026-11-18', itens: [
            'Botões nas respostas do Claude, como no ChatGPT: copiar, gostei / não gostei (marca só sua), ler em voz alta com a voz em português do Windows, compartilhar (copia sua pergunta e a resposta, prontas para colar) e ⋯ com citar na sua mensagem e copiar sem formatação ou em Markdown',
            'Esc não para mais o Claude: a resposta só é interrompida pelo botão Parar (o Esc continua fechando janelas e limpando a procura)',
            'Red Code mais leve com o tempo: o editor de código de uma pasta que ficou 5 minutos fora de vista é fechado (cada um pesava centenas de MB e ficava aberto para sempre); o que tem alteração não salva fica',
        ],
    },
    {
        versao: '1.0.22', data: '2026-11-17', itens: [
            'Grupos na lista de conversas: crie grupos com nome, cor e ícone e coloque conversas neles pelo menu ⋯ ou arrastando; arraste o grupo para mudar a ordem. A lista ganha as divisórias Grupos e Projetos, e as conversas de projetos diferentes aparecem separadas em cartões (feito pelo Guilherme)',
            'Fixadas e Arquivo viram botões ao lado da busca: as Fixadas ficam no topo e o Arquivo no fim, quando ligado. As abas agora são Todas, Ativas, Hoje, Semana e Mês (feito pelo Guilherme)',
            'Subagentes na lista: cada conversa mostra mini-slimes dos agentes que estão rodando nela (feito pelo Guilherme)',
            '/clear sem sair da conversa: limpa o contexto e a próxima mensagem continua na mesma entrada da lista, com o mesmo nome (feito pelo Guilherme)',
            'Player do rodapé: clique ou arraste a barra de progresso para avançar ou voltar a música (feito pelo Guilherme)',
            'Agente parado junto com a conversa: ao parar a resposta (Esc ou Parar), o agente que ela tinha lançado deixa de aparecer como rodando',
        ],
    },
    {
        versao: '1.0.21', data: '2026-11-16', itens: [
            'Mascotes dançam com música: com uma música tocando, de vez em quando (a cada 1 a 3 minutos) os mascotes dançam por alguns segundos. São 12 danças sorteadas, como balancinho, moonwalk, robô, rock, cambalhota e valsinha, e as de grupo: festa com globo de discoteca, coreografia espelhada e karaokê. Pausou a música, eles param',
            'Parar agentes: passe o mouse no mascote de um agente e clique no quadradinho para parar só aquele agente; a conversa continua',
            'Ver o terminal: clique no mascote de um comando rodando em segundo plano para abrir uma aba com a saída dele ao vivo',
            'Pensando sem sumir: quando o Claude pensa por mais de 90 segundos, a conversa continua aparecendo como trabalhando na lista',
        ],
    },
    {
        versao: '1.0.20', data: '2026-11-16', itens: [
            'Quartinho do mascote: cada mascote dos agentes agora mora num quartinho atrás dele. São 9 temas prontos (Gamer, Escritório, Cabana, Biblioteca, Nave, Matrix, Doce, Balada e um que combina com a cor dele) e dá para montar o seu: parede, piso, cores, janela (dia, pôr do sol, noite, chuva, cidade, espaço, Matrix), 13 móveis e enfeites e 6 iluminações. Quem preferir pode deixar só o mascote',
            'Personalidade e atributos: escolha entre 8 personalidades (animado, curioso, zen, caótico, sarcástico, tímido, ranzinza, sonhador). O mascote fala num balão quando você clica nele e de vez em quando sozinho, com frases sorteadas. Energia muda o ritmo, Tagarelice o quanto ele fala, Sono faz cochilar e Carisma faz brilhar',
            'Mais roupas e acessórios: o mascote ganhou roupas com cor própria, estampas, costas (braços, pés, rabo, asas), bochechas, mais chapéus e óculos, e pode usar vários acessórios e até 3 objetos ao mesmo tempo',
            'Editor do mascote em três grupos: Mascote, Quartinho e Personalidade, com prévia grande e o botão Aleatório sorteando tudo, inclusive o quarto',
        ],
    },
    {
        versao: '1.0.19', data: '2026-11-16', itens: [
            'Red Code bem mais leve: com música tocando e uma conversa trabalhando, o uso do processador pela tela caiu de cerca de 50% para 3%. As animações (ponto pulsando, giro e brilho do "trabalhando", anel da pergunta) continuam iguais, só deixaram de pesar',
            'Conversa atualiza só o que mudou: a tela troca apenas o trecho novo em vez de remontar a conversa inteira (3 vezes mais rápido), e o texto que você selecionou não se perde mais quando chega novidade',
            'Janela escondida não trabalha: com o Red Code minimizado ou escondido a conversa aberta deixa de ser consultada, e atualiza na hora quando você volta',
        ],
    },
    {
        versao: '1.0.18', data: '2026-11-13', itens: [
            'Tasks: nova visão no seletor do topo (Chat | Código | Tasks) ou com Ctrl+Shift+T. Mostra num só lugar as conversas trabalhando ou esperando você, o plano de cada uma, os subagentes e pulsos de luz do Claude recebendo e respondendo (feita pelo Guilherme)',
            'Respostas do Claude na Tasks: o painel Agora mostra as respostas que o Claude vai dando em cada conversa, junto com os avisos',
            'Em segundo plano: conversa com comando ou processo ainda rodando (como uma bateria de testes acompanhada no terminal) aparece como "Em segundo plano" na lista e na Tasks',
        ],
    },
    {
        versao: '1.0.17', data: '2026-11-11', itens: [
            'Correção da 1.0.16: as perguntas do Claude voltam a aparecer no Red Code (não ficam mais como "responda no VS Code") e o painel volta a se atualizar sozinho',
            'Botão de extensões de volta no topo da lista',
        ],
    },
    {
        versao: '1.0.16', data: '2026-11-11', itens: [
            'Explorar: botão no topo da lista mostra a árvore da pasta da conversa no lugar da lista; clicar num arquivo abre como aba no ao vivo',
            'Editor no ao vivo: o ao vivo vira o editor de código, com as cores e o tema dele; a edição do Claude anima dentro do editor (vermelho sai, verde entra)',
            'Trava durante a edição do Claude: o arquivo fica só leitura até ele terminar; abas mostram não salvo e cadeado, e fechar com alteração pergunta antes',
            'Versão: em Configurações › Sistema aparece a versão instalada e a que está no GitHub',
        ],
    },
    {
        versao: '1.0.15', data: '2026-11-11', itens: [
            'Credenciais das conversas: quando uma extensão pede a chave ou o token do Trello, a caixa lista (mascarados) os que já apareceram nas suas conversas; um clique preenche',
            'Vídeo no canto sem a tela do YouTube: o vídeo vem sempre direto (yt-dlp), sem título, logo nem botão de play por cima. Sem o yt-dlp, o canto oferece instalar',
        ],
    },
    {
        versao: '1.0.14', data: '2026-11-11', itens: [
            'Alças do vídeo no canto: coladas na borda (arco no canto de cima e tracinho na borda direita); a alça de baixo saiu e o canto de cima redimensiona também com o vídeo encaixado',
            'Esticar a imagem: com o formato mudado pela alça, um botão escolhe entre faixas pretas e a imagem esticada',
            'Arrastar o vídeo ficou à prova de soltar perdido: se o botão do mouse escapar, ele não desanexa nem encaixa sem querer',
        ],
    },
    {
        versao: '1.0.13', data: '2026-11-11', itens: [
            'Tamanho do vídeo no canto: alça nova na borda direita estica só para o lado, o canto de cima também redimensiona com o vídeo encaixado e o duplo clique numa alça volta ao formato do vídeo',
            'Janela solta do vídeo: a barra com os botões aparece ao passar o mouse',
            'Um vídeo só: abrir o vídeo no canto fecha a janela solta',
        ],
    },
    {
        versao: '1.0.12', data: '2026-11-11', itens: [
            'Vídeo no canto sem extensão: o vídeo vem da aba do YouTube que estiver selecionada no navegador (pode minimizar ou cobrir a janela), em qualquer navegador',
            'Extensão do navegador opcional: continua funcionando e, quando instalada, deixa o vídeo mais preciso (sincronia fina, próxima música já pronta). Instale ou veja o status em Configurações › Integrações',
            'Integrações: nova aba em Configurações. O YouTube Music Desktop se conecta por lá, com Integrar e Desativar',
            'Editor ao vivo: feche abas pelo × ou pelo botão do meio do mouse, como no VS Code',
            'Painel Git: não fecha mais ao arrastar a largura dele com o editor ao vivo aberto',
        ],
    },
    {
        versao: '1.0.11', data: '2026-11-11', itens: [
            'Extensões do VS Code: instale um .vsix em Configurações › Extensões e use os painéis dela no botão de peça no topo da lista (extensões de painel, comandos e configurações, como o Royal Trello Diário)',
            'Arquivos citados como link: quando o Claude cita um arquivo como link do Markdown, dá para clicar e abrir, como os outros caminhos',
            'Selos da lista: "Agente rodando" e os outros selos longos cabem na lista (o texto inteiro aparece ao parar o mouse em cima)',
        ],
    },
    {
        versao: '1.0.10', data: '2026-11-11', itens: [
            'Tarefas em segundo plano na lista: conversa com um comando ou teste rodando em segundo plano aparece como trabalhando, com o nome da tarefa',
            'Player com disco pela capa: o disco abre só com o mouse parado na capa do álbum; aberto, continua aberto enquanto o mouse estiver no player',
        ],
    },
    {
        versao: '1.0.9', data: '2026-11-11', itens: [
            'Novidades ao atualizar: depois de cada atualização, esta janela mostra o que entrou. Para rever, vá em Configurações › Sistema › Ver novidades',
            'Player com disco: passe o mouse no player do rodapé e a capa vira um vinil girando, com o nome inteiro, o tempo da música e o botão de anterior',
            'Carregando ao abrir: o Red Code mostra uma tela de carregando até a lista de conversas chegar, em vez da tela vazia',
            'Troca de conversa: com o Claude rodando, trocar de conversa não volta mais sozinho para a anterior',
            'Alt+V: fechar o vídeo não mostra mais aviso',
        ],
    },
    {
        versao: '1.0.8', data: '2026-11-11', itens: [
            'Vídeo fora do Red Code: arraste o vídeo para fora da janela e solte; ele vira uma janela própria, sempre por cima das outras, como o picture-in-picture do navegador',
        ],
    },
    {
        versao: '1.0.7', data: '2026-11-11', itens: [
            'Atalhos configuráveis: em Configurações › Atalhos, troque as teclas do vídeo, da busca, do terminal, da lista, do editor e do mostrar/esconder o Red Code',
            'Alt+V: abre ou fecha o vídeo no canto',
            'Compactar a conversa sozinho: a chave em Configurações volta a ligar',
        ],
    },
    {
        versao: '1.0.6', data: '2026-11-11', itens: [
            'YouTube Music Desktop: o vídeo no canto também funciona com o app (Companion Server); a tela do vídeo diz o que falta para parear',
            'Dois Red Code abertos: se um mais antigo estiver usando a porta, o mais novo avisa e assume assim que o antigo estiver livre',
            'Atualização pelo código não trava mais por causa do package-lock.json',
        ],
    },
    {
        versao: '1.0.5', data: '2026-11-10', itens: [
            'Player do rodapé na hora: tocar ou pausar fora do Red Code aparece em menos de 0,2 s (antes até ~3 s)',
        ],
    },
    {
        versao: '1.0.4', data: '2026-11-10', itens: [
            'Vídeo no canto pela extensão do navegador: o Red Code toca uma cópia muda do vídeo do YouTube / YouTube Music, sincronizada com o que você ouve',
            'Instalar a extensão e o yt-dlp pelo próprio Red Code',
            'Vídeo encaixado acima do player, com alça para diminuir, e um pet comendo pipoca enquanto carrega',
            'Buscar atualizações: botão em Configurações › Sistema',
        ],
    },
];
