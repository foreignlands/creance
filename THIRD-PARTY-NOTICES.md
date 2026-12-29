# Creance 第三方图标声明

应用页使用以下图标标识可启动的第三方产品。名称、商标及图形归各自权利人所有。Creance 与这些产品的提供方没有由此产生的合作、认证或背书关系。

## 来源与归属

源文件存放在 `ui/src/workbench/art/`。以下链接供查证来源，应用运行时使用本地文件。部分命令行工具在启动台使用同一产品的应用图标或品牌图形。

| 启动标识 | 原始文件 | 用途 |
|---|---|---|
| `claude-desktop` | [claude-desktop.png](https://claude.ai/apple-touch-icon.png) | [Claude](https://claude.ai/) 触屏图标 |
| `claude-code` | [claude-code.png](https://claude.com/icon.png) | [Claude](https://claude.com/) 品牌图形 |
| `chatgpt` | [chatgpt.png](https://chatgpt.com/cdn/assets/startup-v2/optimized/assets/favicon-180x180.9e0103ce69.png) | [ChatGPT](https://chatgpt.com/) 触屏图标 |
| `codex` | [codex.png](https://images.ctfassets.net/kftzwdyauwt9/YgXvGzKvVcDvpJGOFyroe/777616dd860276400c9c955688dce373/codex-app.png.png?w=180&fm=png) | [Codex](https://openai.com/codex/) 应用图标，官方 CDN 的 180 px 版本 |
| `opencode-desktop`、`opencode` | [opencode.png](https://opencode.ai/apple-touch-icon-v3.png) | [OpenCode](https://opencode.ai/brand) 触屏图标，Desktop 与 CLI 共用 |
| `antigravity` | [antigravity.png](https://antigravity.google/assets/image/antigravity-logo.png) | [Google Antigravity](https://antigravity.google/) 产品图标 |
| `gemini-cli` | [gemini-cli.png](https://geminicli.com/icon.png) | [Gemini CLI](https://geminicli.com/) 官网图标 |
| `aider` | [aider.png](https://raw.githubusercontent.com/Aider-AI/aider/5dc9490bb35f9729ef2c95d00a19ccd30c26339c/aider/website/assets/icons/android-chrome-192x192.png) | [Aider](https://aider.chat/) 站点图标 |
| `goose` | [goose.svg](https://raw.githubusercontent.com/aaif-goose/goose/250d77def390b48065d22aa8841e1404361b69d8/ui/desktop/src/images/icon.svg) | [goose](https://goose-docs.ai/) 应用图标 |
| `kiro` | [kiro.png](https://kiro.dev/apple-icon.png?4cefa8c54a20b098) | [Kiro](https://kiro.dev/) 触屏图标 |
| `copilot` | [copilot.svg](https://github.githubassets.com/images/modules/site/copilot/copilot-logo.svg) | [GitHub Copilot](https://github.com/features/copilot/cli) 产品图形 |
| `browser` | [browser.svg](https://raw.githubusercontent.com/GoogleChromeLabs/chrome-for-testing/7bf79653dc148967b0fa22ef7c47c7b4b72d2a70/logo.svg) | [Chrome for Testing](https://googlechromelabs.github.io/chrome-for-testing/) 产品图形 |

Claude 的标识归 Anthropic 所有。ChatGPT 与 Codex 的标识归 OpenAI 所有。OpenCode 和其图形是 Anomaly 的商标。Google Antigravity、Gemini CLI 与 Chrome for Testing 使用 Google 的产品标识。Kiro 与 Copilot 分别使用 AWS 与 GitHub 的产品标识。

这些标识不随 Creance 源码许可证重新授权。公开分发前应按实际使用方式复核各品牌许可，包括 [Anthropic 商标规则](https://www.anthropic.com/legal/trademark-guidelines)、[OpenAI 品牌规则](https://openai.com/brand/)、[OpenCode 品牌规则](https://opencode.ai/brand)、[Google 产品兼容性指南](https://partnermarketinghub.withgoogle.com/brands/google/use-cases/product-co-branding/)、[AWS 商标规则](https://aws.amazon.com/trademark-guidelines/)和 [GitHub 品牌规则](https://github.com/logos)。

## 图标文件校验

以下 SHA-256 对应仓库中的图标文件。`goose.svg` 仅清理两处行末空格，图形保持原样。上游文件的 SHA-256 为 `b4a9ab0aa1da378732f41c0e00733e7a37c9b97bab368ea6fddc25821ddbefc2`。

```text
9242d14983bd63790790581471f6e33ba09a143feb841598107635d58ea96018  aider.png
193ba1805de11c23cd0c7a1df92aa0a886708e57350f6f7766100afe5befed73  antigravity.png
507ae6ce47a28fe27ee6707fca5ea2aa5f8b9ca5d883be18b5b645df6553176a  browser.svg
c450a1e3c375bf5c6d1db10327b59a58f5bd6e4990ffdbf6f292e3d161c668de  chatgpt.png
733f24f4c52acb15eb0fbded1cf40eb42b4ba8e62b882acac70b6234b50919a8  claude-code.png
5fd004903f93a4421e20f8b60791d9e501e9f547e99c8637e62c9a2ec798e884  claude-desktop.png
0618e611cb204b1b927ebf709f4c06ea9fea63e273172ddddeb9442db55399e7  codex.png
4b0ff2457fe92b3fdefdf52e7917221b9139af4529ea036a61a76ba521279b01  copilot.svg
351e9f5b1bf863d738cd7be4ed040a625a1419450ae7fc490143e4042b7c2438  gemini-cli.png
37336fababd584d2b2a1818136b01ebf60cb45415f5a4230be304865282bbbde  goose.svg
eaf4e3a56ad089982e2b06d1d7bcbded64b24b7df946a3991ad8fcc778ee46c6  kiro.png
2f2d5687a641f7fc1c3931072249a5984660375c091064fe8b374e4e43a8656c  opencode.png
```

## 开源素材

以下三个文件与其上游仓库中的素材相同。相关仓库采用 Apache License 2.0，正文附后。商标使用须另外遵守权利人的规定。

- [Aider](https://github.com/Aider-AI/aider/blob/5dc9490bb35f9729ef2c95d00a19ccd30c26339c/LICENSE.txt) 的 `aider.png`
- [Chrome for Testing](https://github.com/GoogleChromeLabs/chrome-for-testing/blob/7bf79653dc148967b0fa22ef7c47c7b4b72d2a70/LICENSE) 的 `browser.svg`
- [goose](https://github.com/aaif-goose/goose/blob/250d77def390b48065d22aa8841e1404361b69d8/LICENSE) 的 `goose.svg`，Copyright 2024 Block, Inc.

```text

                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
```
