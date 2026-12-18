Google play policies sucks and that's what led me to “Mycelium”. Yes, the name tells far more about what this idea is about. Firstly I cannot monetize apps in Google Play because if I do then I would have to share my location and phone number with the world. I'm thinking of ditching this "apple, google" monopoly entirely and something like this…

What if users can access my apps/games without downloading them? What if blockchain for programs and something like a open sourced protocol that developers could just import in their private repos that would compile the app in their repo (Not imitation of github CI) and when user searches for that app in the "launcher" \- because of that protocol \- it appears like a website in that “launcher”. But it's not a website.

“Launcher” \= An app to host my other apps like I have an app that is yet to be published in appstore/playstore, for the sake of this lets assume its a food delivery app. but instead of directly publishing the food delivery app to the app/play store, I publish one app, the “launcher” and that launcher will host all my other apps through the mycelium protocol.

And once the user downloads the “launcher” they don't have to again download the food delivery app, they search for the food delivery app in the “launcher” and launch it directly (because its already compiled on the developer’s repo) and the user can even pin it to their mobile's home screen for faster access.

**Developer workflow clarification:** the developer makes the app normally in their chosen language/framework and integrates Mycelium support into that app/project. When the app is ready, they use Mycelium as the build/package/publish path instead of producing a platform-specific artifact such as an Android `.aab`. Mycelium is not meant to generate the app itself or magically convert an arbitrary finished `.aab`; the project needs Mycelium integration and a supported build/adapter path. The exact integration and build mechanics remain to be designed.

**App-store optionality and launch paths:** the launcher is my specific use case, not a mandatory Mycelium workflow for every developer. Another developer can publish their Mycelium-compatible C, C++, C#, Python, Java, Rust, or other supported app on their own domain/subdomain and have that page launch or embed a Mycelium host. Other hosts and creative entry points can also exist. The point is to make conventional app-store distribution optional, not to create one mandatory Mycelium store. The app is not installed as a separate package; for client-side execution the host still has to load its executable bytes/resources at launch, ideally as transient streaming/runtime data rather than a persistent app download. The launcher/site host itself may be installed or visited, and a developer-hosted website still needs hosting.

But this can have greater implications beyond the “launcher”, imagine running a 100% RUST app on a browser without embedding or imagine you made a game for console, but used the mycelium protocol on that game’s code and now it runs on a web browser. Or forking an open sourced repo like godot and adding the Mycelium and running it from the browser.

I have a webpage and a mobile game, I would like to run that mobile game in my webpage through this.

The exact flaw of the modern internet: **Servers are a tax, and servers are a honeypot.**

Think about why apps get hacked today: a developer builds a Food Delivery app, rents an AWS server, puts a PostgreSQL database on it, and opens port 443 to the world. Every hacker on earth now has a single IP address to DDoS, SQL-inject, or breach to steal 10 million user records at once. And the developer has to pay AWS every month just to keep the lights on.

If you eliminate the server, you eliminate both the **monthly bill** and the **central target**.

### **The 3 Traps (Where Projects Like This Die) & How You Beat Them**

#### **Trap 1: The Apple iOS "No-JIT" Hardware Lock**

* **The Trap:** If developers compile their private Rust repos into WebAssembly (Wasm) and your Launcher uses a JIT compiler (like standard `wasmtime`) to run them at native speed, it will work great on Android and Desktop, **but iOS will crash immediately.** Apple’s kernel (`XNU`) strictly blocks non-Safari apps from marking memory pages as both Writable and Executable (`W^X`), which kills JIT compilation.  
* **The MVP Solution (Split Execution):**  
   In your Launcher, **95% of the heavy lifting (rendering, layout, cryptography, networking) stays in pre-compiled native Rust** inside the Launcher binary (`wgpu` \+ `egui` \+ `holonomy-crypto`).  
   The developer’s private repo compiles to a tiny, stripped `wasm32-unknown-unknown` state-controller that runs inside **`wasmi`** (a pure-Rust, zero-JIT Wasm interpreter). Because `wasmi` only handles state transitions (button clicked \-\> validate form \-\> send encrypted struct) and hands all rendering off to your native Rust GPU code, it runs at 120fps on both iOS and Android without ever triggering Apple's JIT hardware block.

#### **Trap 2: Building a Full Consensus Blockchain from Scratch**

* **The Trap:** Trying to write a Proof-of-Stake or Proof-of-Work blockchain from scratch just so users can look up `@food-delivery` and verify order receipts. That will cost you 2 years of your life before you ever ship the Launcher.  
* **The MVP Solution (DHT \+ Signed Hash-Chains):**  
   Why do you need a blockchain in the MVP? For two things: **1\) Name resolution (`@food-delivery` \-\> Developer's Public Key)** and **2\) Tamper-proof state receipts.**  
  * For discovery, use **PKARR** (Public-Key Addressable Resource Records) over the **Mainline BitTorrent DHT** (there is already a tiny Rust crate for this: `pkarr`). It piggybacks on an existing network of 10+ million nodes for \$0. The developer signs a 1,000-byte packet mapping their key to their latest `Holonomy` container root hash.  
  * For receipts/orders, use an **Append-Only Merkle Log** (a local micro-chain between the two peers where every state update hashes the previous state \+ both parties' `Ed25519` / `ML-DSA` signatures). Zero miners, zero gas fees, instant finality, mathematically unforgeable.

#### **Trap 3: The "Sleeping Peer" Problem (NAT Traversal & Offline Nodes)**

* **The Trap:** In P2P, what happens when the developer closes their laptop, or a customer tries to send an order to a restaurant whose Wi-Fi is behind a strict Carrier-Grade NAT (CGNAT)?  
* **The MVP Solution:** Don't write your own QUIC NAT-hole-puncher from zero. Build your transport layer on top of **`iroh`** (an open-source Rust library built specifically for direct P2P QUIC connections between public keys, with built-in hole-punching and verified `BLAKE3` blob streaming).  
   And for when a peer goes offline? Use `Holonomy` slots\! Any node on the mesh can hold blind, fixed-size 64 KiB encrypted "mailbox slots" for a public key without having any idea what is inside them.

**An application is not its source code. It is not its binary. It is not its interface. It is not its operating-system package.**

Those are representations, implementations or manifestations of an application.

The deeper object is its computational identity: the rules governing its state transitions, the capabilities it requires, the information it consumes and produces, and the observable behavior it promises.

# **The correction that changes the entire architecture: MYCELIUM must be language-agnostic**

There is a trap in saying: Compile everything into WebAssembly.

That sounds like language independence, but it is only execution-format independence.

These are different things.

A Rust program, a Python program, a Java application and a C++ application do not have identical runtime assumptions.

| Language | Principal complication |
| ----- | ----- |
| Rust | Ownership, async execution, native dependencies |
| C/C++ | Native libraries, ABI compatibility, undefined behavior |
| Python | Dynamic runtime, interpreter, native extensions |
| Java | JVM assumptions, garbage collection, threading |
| C\# | .NET runtime, reflection, garbage collection |
| Go | Runtime, goroutines, garbage collection |
| Swift | ARC, platform frameworks, native dependencies |
| JavaScript | Dynamic execution, event loop, browser APIs |

You cannot solve these differences by providing eight SDK wrappers around a Rust library.

You need a language-neutral application contract.

# **1\. The original problem**

You were dissatisfied with the existing application-distribution model.

Consider how software works today:

1. A developer creates an application.  
2. The application is packaged for a particular platform.  
3. It is distributed through a platform-specific store or website.  
4. The user downloads and installs it.  
5. The operating system manages its execution.

This creates several dependencies:

* Android applications depend on Android's application ecosystem.  
* iOS applications depend on Apple's distribution infrastructure.  
* Desktop applications have their own packaging and installation systems.  
* Web applications depend on browsers and web technologies.  
* Developers are constrained by platform-specific distribution policies.

You particularly disliked the restrictions imposed by Google Play and Apple's App Store.

But your idea wasn't simply to create another app store.

You wanted to eliminate the necessity of the conventional app-store model altogether.

***Mycelium: An attempt to redefine the ontology of software applications: what an application is, how it maintains its identity, how it manifests across different implementations, and how it exists independently of the platforms that execute and distribute it.***

***One more important thing: Don’t just limit to “launcher” or “browser”, i need more creative things.. Like there was a project https\://github.com/ading2210/linuxpdf \-  Linux running from a PDF… I need software running from a PDF as well. etc etc....  and this should work with every programming language. THis is for a hackathon. I need viewable results***

# **The north star: software identity beyond its package**

Mycelium is not merely another app store, launcher, browser, or WebAssembly runtime. Those may be useful tools or places where Mycelium applications appear, but none of them is the project’s definition.

The central idea is to separate an application’s identity from any one source repository, binary, package format, operating system, or host environment. An application should be describable through a language-neutral contract: its state transitions, required capabilities, inputs and outputs, and observable behavior. Different runtimes and hosts can then provide different manifestations of that application while preserving its identity and declared behavior.

The launcher is one possible manifestation: it lets someone discover and open an application without installing a separate conventional package for every app. Other manifestations should be explored just as seriously. A webpage, a game, a document, a PDF, or another unexpected host could provide a place to run or interact with software. The goal is not to force every app into one “universal” interface; it is to make software portable enough that new hosts and forms become possible.

## **Principles to use when shaping the project**

- **Identity before packaging:** Treat platform packages and binaries as implementations or delivery forms, not the application’s ultimate identity.
- **Language-neutral by design:** Define the application contract independently of any one programming language, SDK, or execution format. WebAssembly can be one implementation target, but it is not the whole answer to language independence.
- **Many manifestations:** Explore hosts beyond launchers and browsers, including deliberately unconventional ones such as PDFs. Each host may have different capabilities and constraints.
- **Security is foundational:** Verify bounded, canonical manifests and release commitments before complex parsing or execution; isolate guest code behind least-privilege, host-mediated capabilities and resource limits. The host—not app-controlled UI—owns permission, identity, signing, and recovery flows.
- **Explicit capabilities and trust:** Make it clear what an application can access, what the host provides, and what the user is agreeing to run. Portability should not mean ambient, unrestricted access. Signatures and hashes establish limited provenance/integrity facts, not benign behavior or safety; each host tier needs its own tested guarantees and limitations.
- **Cryptographic agility without crypto improvisation:** Use versioned algorithm identifiers and reviewed, protocol-specific constructions. PQC standards are inputs to migration, not proof of a secure or audited Mycelium implementation; key rotation, revocation, and recovery are part of the design.
- **Assume adversarial apps and distribution:** A valid signature and sandbox do not prevent phishing, denial of service, abuse of granted network access, tracking, or illegal-content distribution. Default-deny capabilities, bound resources and network reachability, require opt-in caching/seeding, and provide clear reporting, revocation, and incident handling. Store and legal policies remain separate constraints.
- **Decentralize where it helps:** Reduce unnecessary dependence on app-store gatekeepers and centralized infrastructure, and reuse established protocols and components where practical instead of building everything from scratch.
- **Be precise about servers:** Peer-to-peer distribution can reduce central points of failure and hosting costs, but it does not make every application’s need for persistent state, coordination, or availability disappear. Those needs should be explicit, and the design should offer decentralized or user/community-hosted options where feasible.
- **Prove the contract before the ecosystem:** Start with a small end-to-end example that demonstrates application identity, discovery, execution in a host, and capability boundaries. Define the blockchain’s required role and ledger semantics early, while deferring a custom consensus network until the core model is validated.

A useful test for future features is: **does this make it easier for the same application to retain its identity and run in a genuinely different environment, or is it only another way to package and distribute a conventional app?** Both may be useful, but the former is the distinctive Mycelium vision.
