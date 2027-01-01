# Changelog

## 0.7.1

- A ordem das abas agora é **Buscar**, **Instalados** e **Atualizações**, tanto na janela ampla quanto na compacta.
- A Central continua abrindo em **Atualizações** pelo menu de aplicativos e pelo indicador do GNOME.

## 0.7.0

- Organiza a Central em três abas com navegação adaptada à largura da janela.
- Permite buscar pacotes com o yay pelo nome ou pela descrição e filtrar os resultados por origem. Use **Ctrl+K** para abrir a busca.
- Adiciona instalação individual dos repositórios e do AUR com confirmação e acesso à página do pacote no AUR.
- Lista os pacotes instalados mesmo sem internet e permite removê-los com confirmação e verificação de dependências.
- Mostra ícones de aplicativos e símbolos de categoria na busca, nas atualizações e no progresso. O pacote opcional `archlinux-appstream-data` amplia a cobertura de ícones.
- Abre o terminal automaticamente se uma operação falhar.

## 0.6.0

- Migra a interface GTK 4, a consulta de pacotes e a autenticação para um executável em Rust.
- Usa Cairo por padrão e consulta os repositórios em um processo separado.
- Mantém a busca, o andamento por pacote, o terminal e a opção de reiniciar.
- Atualiza o indicador do GNOME para usar o verificador nativo. O GNOME pode carregar essa mudança apenas na próxima sessão.

## 0.5.0

- Redesenha a Central em GTK 4 e libadwaita com resumo da consulta, listas por repositório e indicação discreta de reinício.
- Permite buscar por pacote ou origem com contagens filtradas e consultar novamente com Ctrl+R ou F5.
- Simplifica as telas de consulta, sistema atualizado, falha e instalação, com progresso por pacote e terminal recolhível.
- Atualiza os diálogos de autenticação e reinicialização.

## 0.4.7

- Corrige o reconhecimento do andamento dos pacotes e a lista exibida ao final.
- Avisa antes de atualizar kernels conhecidos ou microcódigo e oferece reiniciar ao concluir.

## 0.4.6

- Simplifica a interface, mostra um indicador durante a consulta e oferece uma opção para verificar novamente.
- Acrescenta o diálogo Sobre ao menu da janela e uma lista resumida dos pacotes processados.
- Mostra o andamento de cada pacote durante a instalação, com estados de fila, execução, conclusão e falha.
- Mantém a saída do terminal recolhida e acessível pelo botão **Ver terminal**.
- Corrige a consulta temporária no pacman 7 quando executada com fakeroot.

## 0.4.5

- Sincroniza bases temporárias para mostrar a prévia atual dos repositórios sem alterar a base real do pacman.
- Consulta o AUR separadamente e usa o mesmo verificador no indicador GNOME.
- Executa `yay -Syyu` ao instalar para forçar nova sincronização.

## 0.4.4

- Refina a lista com marcadores coloridos por categoria e contagem em cada grupo.
- Mostra quantos pacotes correspondem à busca em relação ao total.

## 0.4.3

- Remove os controles manuais para responder perguntas durante a atualização.
- Mantém `--noconfirm` e respostas automáticas para os menus de atualização do yay.

## 0.4.2

- Atualiza a lista de pacotes ao reabrir uma Central que já estava aberta.

## 0.4.1

- Desativa explicitamente menus e perguntas do yay que continuavam ativos na configuração padrão do usuário.
- Define respostas para menus de upgrade, limpeza, diffs e edição, e desativa a remoção interativa de dependências de compilação.

## 0.4.0

- Executa `yay -Syu` dentro da Central, com o diálogo de senha na janela do aplicativo.
- Inicia a atualização ao clicar no botão e usa `--noconfirm` para não pedir outras respostas.
- Atualiza o contador da extensão logo após uma atualização bem-sucedida.
- Corrige a extensão para os componentes de barra do GNOME Shell 51.

## 0.3.0

- Adiciona extensão GNOME para consultar yay periodicamente e notificar quando encontrar atualizações.
- O ícone da barra superior abre diretamente a Central de atualizações.
- O instalador instala e ativa a extensão para o usuário atual.
- Agrupa os pacotes na Central por Core, Extra, Multilib e AUR.

## 0.2.0

- Usa `yay -Qu` para mostrar atualizações de repositórios e AUR.
- Executa `yay -Syu` em um terminal interativo, para que senha, revisão de PKGBUILDs e confirmações permaneçam visíveis.
- Permite conferir novamente a lista depois da atualização.

## 0.1.0

- Primeira versão da interface GTK 4 / libadwaita em português.
- Lista pacotes atualizáveis dos repositórios configurados usando a base local do pacman.
- Permite buscar pacotes e revisar as versões antes da atualização completa.
- Executa `pacman -Syu` com autenticação Polkit e mostra o registro da operação.
- Inclui ícone vetorial e instalador por usuário.
