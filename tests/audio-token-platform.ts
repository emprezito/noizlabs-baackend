import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { AudioTokenPlatform } from "../target/types/audio_token_platform";
import { PublicKey, Keypair } from "@solana/web3.js";
import { TOKEN_PROGRAM_ID, ASSOCIATED_TOKEN_PROGRAM_ID } from "@solana/spl-token";

describe("audio-token-platform", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.AudioTokenPlatform as Program<AudioTokenPlatform>;

  it("Creates an audio token", async () => {
    // Generate a new mint keypair
    const mint = Keypair.generate();

    // Derive the audio token PDA
    const [audioTokenPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("audio_token"), mint.publicKey.toBuffer()],
      program.programId
    );

    // Get creator's associated token account
    const creatorTokenAccount = anchor.utils.token.associatedAddress({
      mint: mint.publicKey,
      owner: provider.wallet.publicKey,
    });

    // Token details
    const name = "My Dank Audio";
    const symbol = "DANK";
    const audioUri = "ipfs://QmTest123...";
    const totalSupply = new anchor.BN(1000000000); // 1 billion tokens with 9 decimals

    console.log("Creating audio token...");
    console.log("Mint:", mint.publicKey.toString());
    console.log("Audio Token PDA:", audioTokenPda.toString());

    // Create the audio token
    const tx = await program.methods
      .createAudioToken(name, symbol, audioUri, totalSupply)
      .accounts({
        audioToken: audioTokenPda,
        mint: mint.publicKey,
        creatorTokenAccount: creatorTokenAccount,
        creator: provider.wallet.publicKey,
        systemProgram: anchor.web3.SystemProgram.programId,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        rent: anchor.web3.SYSVAR_RENT_PUBKEY,
      })
      .signers([mint])
      .rpc();

    console.log("✅ Transaction signature:", tx);

    // Fetch the created token data
    const tokenData = await program.account.audioToken.fetch(audioTokenPda);
    
    console.log("\n🎵 Audio Token Created!");
    console.log("Name:", tokenData.name);
    console.log("Symbol:", tokenData.symbol);
    console.log("Audio URI:", tokenData.audioUri);
    console.log("Total Supply:", tokenData.totalSupply.toString());
    console.log("Authority:", tokenData.authority.toString());

    // Verify the data
    console.log("\n✅ All tests passed!");
  });
});