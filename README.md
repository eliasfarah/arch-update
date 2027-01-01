# Central de atualizações do Arch

Aplicativo em Rust com GTK 4 e libadwaita em português para atualizar o Arch Linux, buscar pacotes nos repositórios e no AUR e gerenciar instalações com o `yay`.

## Instalação

Requer Arch Linux com GNOME Shell 51, `yay`, `sudo`, `fakeroot`, GTK 4.16 ou mais recente, libadwaita 1.6 ou mais recente e `desktop-file-utils`. Para compilar, instale Rust estável com Cargo e `base-devel`.

O pacote opcional `archlinux-appstream-data` fornece ícones para aplicativos disponíveis nos repositórios. A Central também usa os ícones dos aplicativos instalados e do tema local. Quando não encontra uma imagem, usa o símbolo da categoria do pacote.

Clone ou extraia o projeto e execute o instalador.

```sh
./install.sh
```

Depois, procure **Central de atualizações do Arch** no menu de aplicativos.
O instalador também ativa o indicador do GNOME. Ele atualiza a consulta segura a cada 15 minutos, mostra uma notificação quando a lista de atualizações muda e abre a Central ao clicar no ícone da barra superior. Se o GNOME não reconhecer uma extensão recém-instalada, ela fica marcada para ativação na próxima sessão.

Ao abrir a Central novamente pelo indicador, a lista é consultada outra vez.

## Uso

### Buscar e instalar

1. Abra **Buscar** com **Ctrl+K** e digite um nome ou palavras da descrição. Pressione **Enter** ou clique em **Buscar** para consultar o `yay -Ss`.
2. Use o filtro de origem para ver apenas os repositórios ou o AUR. A lista prioriza nomes exatos e exibe 40 pacotes por vez. Clique em **Mostrar mais** para continuar.
3. Confira o nome, a versão e a origem. Clique em **Instalar** e confirme. A Central executa `yay -S --needed` para o pacote da origem selecionada. O yay pode instalar dependências.
4. Para pacotes do AUR, use **Ver pacote no AUR** para revisar o PKGBUILD. A instalação usa `--noconfirm` e executa os scripts da comunidade sem a revisão interativa do yay.

### Remover

Abra **Instalados** para listar os pacotes locais com `yay -Qs`. O filtro por nome ou descrição funciona sem internet. Clique na lixeira e confira o pacote antes de confirmar. A remoção usa `yay -R`, mantém as dependências e respeita as verificações do pacman. A lixeira também aparece na busca para pacotes já instalados.

Acompanhe a operação pelo painel de progresso. Em caso de erro, o terminal abre com os detalhes. Ao voltar, a Central recarrega os dados. Use **Ctrl+R** ou **F5** para repetir a consulta da aba atual.

### Atualizar o sistema

- A lista sincroniza bases temporárias dos repositórios, sem alterar a base real do pacman, e consulta o AUR separadamente. A consulta não instala pacotes.
- Os pacotes aparecem agrupados por repositório. Busque pelo nome do pacote ou pela origem. O filtro só muda a visualização.
- Use **Ctrl+R** ou **F5** para consultar novamente. O aviso **Reinício necessário** aparece sob o horário quando há uma atualização de kernel reconhecido ou microcódigo.
- Ao clicar em **Instalar tudo**, o `yay -Syyu` força outra sincronização e pode encontrar atualizações que chegaram depois da prévia.
- A senha é pedida em um diálogo da Central e enviada ao `sudo` por um canal local privado. A Central não grava a senha em arquivo nem a exibe no registro.
- Durante a instalação, a Central mostra o andamento por pacote e marca os concluídos. A saída detalhada do terminal fica recolhida em **Ver terminal**.
- Ao clicar em **Instalar tudo**, o yay usa `--noconfirm` e desativa menus de limpeza, diffs e edição, mesmo que estejam ligados na configuração do usuário. Instala tudo que encontrar após sincronizar. A lista pode mudar desde a prévia.
- Com `--noconfirm`, o yay não abre a revisão interativa de diferenças dos pacotes do AUR. Confira os pacotes mostrados na Central antes de iniciar.
- Depois de uma atualização bem-sucedida, o contador da extensão é atualizado imediatamente.
- Ao terminar, clique em **Conferir atualizações** para atualizar a lista.

Como a atualização é completa, mantenha o computador ligado até o processo terminar.


## Desenvolvimento

```sh
cargo test --release --locked
cargo clippy --release --all-targets -- -D warnings
cargo build --release --locked
target/release/arch-update-center --check
```

O teste da interface requer uma sessão gráfica. Os testes de autenticação e de gerenciamento de pacotes usam processos simulados. O teste de interface cobre busca, filtro, confirmação, cancelamento, instalação, falha de remoção e remoção bem-sucedida. A opção `--check` faz uma consulta real e retorna JSON para a extensão do GNOME. Use `--check --force` para sincronizar novamente a base temporária.

A Central usa Cairo por padrão para reduzir o custo de inicialização. Para testar outro renderizador, defina `GSK_RENDERER`. Com a Central fechada, execute `ARCH_UPDATE_PROFILE=1 ~/.local/bin/arch-update-center` para observar os eventos `first-frame` (primeiro quadro desenhado) e `ready` (fim da consulta, inclusive em caso de erro). A velocidade da consulta depende da rede e dos espelhos.
