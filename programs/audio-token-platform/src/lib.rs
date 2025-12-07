use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, Token, TokenAccount, MintTo, Transfer};
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::metadata::{
    create_metadata_accounts_v3,
    CreateMetadataAccountsV3,
    Metadata as Metaplex,
    mpl_token_metadata::types::DataV2,
};

declare_id!("BdLFRJjL3SU84L783JgTeDyyuNgQCqa5KD4148f5UX2q");

#[program]
pub mod audio_token_platform {
    use super::*;

    /// Create audio token with bonding curve AND Metaplex metadata
    pub fn create_audio_token_with_curve(
        ctx: Context<CreateAudioTokenWithCurve>,
        name: String,
        symbol: String,
        metadata_uri: String,  // This should be the NFT.Storage IPFS URL
        total_supply: u64,
        initial_price: u64,
    ) -> Result<()> {
        let audio_token = &mut ctx.accounts.audio_token;
        let bonding_curve = &mut ctx.accounts.bonding_curve;
        
        // 1. Store custom metadata
        audio_token.authority = ctx.accounts.creator.key();
        audio_token.name = name.clone();
        audio_token.symbol = symbol.clone();
        audio_token.audio_uri = metadata_uri.clone();
        audio_token.mint = ctx.accounts.mint.key();
        audio_token.total_supply = total_supply;
        audio_token.created_at = Clock::get()?.unix_timestamp;
        audio_token.bump = ctx.bumps.audio_token;
        
        // 2. Initialize bonding curve
        bonding_curve.mint = ctx.accounts.mint.key();
        bonding_curve.creator = ctx.accounts.creator.key();
        bonding_curve.sol_reserves = 0;
        bonding_curve.token_reserves = total_supply;
        bonding_curve.initial_price = initial_price;
        bonding_curve.tokens_sold = 0;
        bonding_curve.bump = ctx.bumps.bonding_curve;
        
        msg!("🎵 Creating token: {} ({})", symbol, name);
        
        // 3. Create Metaplex metadata (makes it show in wallets!)
        let mint_key = ctx.accounts.mint.key();
        let token_seeds = &[
            b"audio_token",
            mint_key.as_ref(),
            &[audio_token.bump],
        ];
        let signer_seeds = &[&token_seeds[..]];
        
        let metadata_data = DataV2 {
            name: name.clone(),
            symbol: symbol.clone(),
            uri: metadata_uri.clone(),
            seller_fee_basis_points: 0,
            creators: None,
            collection: None,
            uses: None,
        };
        
        let audio_token_info = audio_token.to_account_info();
        
        let metadata_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_metadata_program.to_account_info(),
            CreateMetadataAccountsV3 {
                metadata: ctx.accounts.metadata_account.to_account_info(),
                mint: ctx.accounts.mint.to_account_info(),
                mint_authority: audio_token_info.clone(),
                update_authority: audio_token_info,
                payer: ctx.accounts.creator.to_account_info(),
                system_program: ctx.accounts.system_program.to_account_info(),
                rent: ctx.accounts.rent.to_account_info(),
            },
            signer_seeds,
        );
        
        create_metadata_accounts_v3(
            metadata_ctx,
            metadata_data,
            true,  // is_mutable
            true,  // update_authority_is_signer
            None,  // collection_details
        )?;
        
        msg!("✅ Metaplex metadata created!");
        
        // 4. Mint tokens to bonding curve
        let mint_key = ctx.accounts.mint.key();
        let seeds = &[
            b"audio_token",
            mint_key.as_ref(),
            &[audio_token.bump],
        ];
        let signer = &[&seeds[..]];
        
        let cpi_accounts = MintTo {
            mint: ctx.accounts.mint.to_account_info(),
            to: ctx.accounts.curve_token_account.to_account_info(),
            authority: audio_token.to_account_info(),
        };
        
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::mint_to(cpi_ctx, total_supply)?;
        
        msg!("✅ Token created with bonding curve!");
        
        Ok(())
    }

    /// Buy tokens from the bonding curve
    pub fn buy_tokens(
        ctx: Context<BuyTokens>,
        amount: u64,
    ) -> Result<()> {
        let bonding_curve = &mut ctx.accounts.bonding_curve;
        
        require!(amount > 0, ErrorCode::InvalidAmount);
        require!(bonding_curve.token_reserves >= amount, ErrorCode::InsufficientTokens);
        
        // Constant product formula: x * y = k
        let k = (bonding_curve.token_reserves as u128)
            .checked_mul(bonding_curve.sol_reserves as u128)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        let new_token_reserves = bonding_curve.token_reserves
            .checked_sub(amount)
            .ok_or(ErrorCode::InsufficientTokens)?;
        
        let new_sol_reserves = if new_token_reserves > 0 {
            (k / new_token_reserves as u128) as u64
        } else {
            return Err(ErrorCode::InvalidAmount.into());
        };
        
        let sol_needed = new_sol_reserves
            .checked_sub(bonding_curve.sol_reserves)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        let platform_fee = sol_needed / 100;
        let total_cost = sol_needed + platform_fee;
        
        msg!("💰 Buying {} tokens for {} lamports", amount / 1_000_000_000, total_cost);
        
        // Transfer SOL to curve
        let transfer_to_curve = anchor_lang::solana_program::system_instruction::transfer(
            &ctx.accounts.buyer.key(),
            &bonding_curve.key(),
            sol_needed,
        );
        
        anchor_lang::solana_program::program::invoke(
            &transfer_to_curve,
            &[
                ctx.accounts.buyer.to_account_info(),
                bonding_curve.to_account_info(),
            ],
        )?;
        
        // Transfer fee to platform
        let transfer_fee = anchor_lang::solana_program::system_instruction::transfer(
            &ctx.accounts.buyer.key(),
            &ctx.accounts.platform_fee_account.key(),
            platform_fee,
        );
        
        anchor_lang::solana_program::program::invoke(
            &transfer_fee,
            &[
                ctx.accounts.buyer.to_account_info(),
                ctx.accounts.platform_fee_account.to_account_info(),
            ],
        )?;
        
        // Transfer tokens
        let seeds = &[
            b"bonding_curve",
            bonding_curve.mint.as_ref(),
            &[bonding_curve.bump],
        ];
        let signer = &[&seeds[..]];
        
        let cpi_accounts = Transfer {
            from: ctx.accounts.curve_token_account.to_account_info(),
            to: ctx.accounts.buyer_token_account.to_account_info(),
            authority: bonding_curve.to_account_info(),
        };
        
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, amount)?;
        
        // Update state
        bonding_curve.sol_reserves = new_sol_reserves;
        bonding_curve.token_reserves = new_token_reserves;
        bonding_curve.tokens_sold = bonding_curve.tokens_sold
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        msg!("✅ Purchase complete!");
        
        Ok(())
    }

    /// Sell tokens back to bonding curve
    pub fn sell_tokens(
        ctx: Context<SellTokens>,
        amount: u64,
    ) -> Result<()> {
        let bonding_curve = &mut ctx.accounts.bonding_curve;
        
        require!(amount > 0, ErrorCode::InvalidAmount);
        require!(bonding_curve.tokens_sold >= amount, ErrorCode::InsufficientSoldTokens);
        
        let k = (bonding_curve.token_reserves as u128)
            .checked_mul(bonding_curve.sol_reserves as u128)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        let new_token_reserves = bonding_curve.token_reserves
            .checked_add(amount)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        let new_sol_reserves = (k / new_token_reserves as u128) as u64;
        
        let sol_to_return = bonding_curve.sol_reserves
            .checked_sub(new_sol_reserves)
            .ok_or(ErrorCode::InsufficientLiquidity)?;
        
        let sell_fee = sol_to_return / 50; // 2%
        let sol_after_fee = sol_to_return - sell_fee;
        
        msg!("💸 Selling {} tokens for {} lamports", amount / 1_000_000_000, sol_after_fee);
        
        // Transfer tokens to curve
        let cpi_accounts = Transfer {
            from: ctx.accounts.seller_token_account.to_account_info(),
            to: ctx.accounts.curve_token_account.to_account_info(),
            authority: ctx.accounts.seller.to_account_info(),
        };
        
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_ctx, amount)?;
        
        // Transfer SOL to seller
        **bonding_curve.to_account_info().try_borrow_mut_lamports()? -= sol_after_fee;
        **ctx.accounts.seller.to_account_info().try_borrow_mut_lamports()? += sol_after_fee;
        
        // Transfer fee to platform
        **bonding_curve.to_account_info().try_borrow_mut_lamports()? -= sell_fee;
        **ctx.accounts.platform_fee_account.to_account_info().try_borrow_mut_lamports()? += sell_fee;
        
        // Update state
        bonding_curve.sol_reserves = new_sol_reserves;
        bonding_curve.token_reserves = new_token_reserves;
        bonding_curve.tokens_sold = bonding_curve.tokens_sold
            .checked_sub(amount)
            .ok_or(ErrorCode::MathOverFlow)?;
        
        msg!("✅ Sale complete!");
        
        Ok(())
    }
}

// ============================================================================
// ACCOUNT STRUCTURES
// ============================================================================

#[derive(Accounts)]
#[instruction(name: String, symbol: String)]
pub struct CreateAudioTokenWithCurve<'info> {
    #[account(
        init,
        payer = creator,
        space = 8 + AudioToken::INIT_SPACE,
        seeds = [b"audio_token", mint.key().as_ref()],
        bump
    )]
    pub audio_token: Account<'info, AudioToken>,
    
    #[account(
        init,
        payer = creator,
        space = 8 + BondingCurve::INIT_SPACE,
        seeds = [b"bonding_curve", mint.key().as_ref()],
        bump
    )]
    pub bonding_curve: Account<'info, BondingCurve>,
    
    #[account(
        init,
        payer = creator,
        mint::decimals = 9,
        mint::authority = audio_token,
    )]
    pub mint: Account<'info, Mint>,
    
    #[account(
        init,
        payer = creator,
        associated_token::mint = mint,
        associated_token::authority = bonding_curve,
    )]
    pub curve_token_account: Account<'info, TokenAccount>,
    
    /// Metaplex metadata account
    /// CHECK: Checked by Metaplex program
    #[account(mut)]
    pub metadata_account: UncheckedAccount<'info>,
    
    #[account(mut)]
    pub creator: Signer<'info>,
    
    /// Metaplex Token Metadata Program
    pub token_metadata_program: Program<'info, Metaplex>,
    
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct BuyTokens<'info> {
    #[account(
        mut,
        seeds = [b"bonding_curve", mint.key().as_ref()],
        bump = bonding_curve.bump,
    )]
    pub bonding_curve: Account<'info, BondingCurve>,
    
    #[account(mut)]
    pub mint: Account<'info, Mint>,
    
    #[account(
        mut,
        associated_token::mint = mint,
        associated_token::authority = bonding_curve,
    )]
    pub curve_token_account: Account<'info, TokenAccount>,
    
    #[account(
        init_if_needed,
        payer = buyer,
        associated_token::mint = mint,
        associated_token::authority = buyer,
    )]
    pub buyer_token_account: Account<'info, TokenAccount>,
    
    #[account(mut)]
    pub buyer: Signer<'info>,
    
    /// CHECK: Platform fee account
    #[account(mut)]
    pub platform_fee_account: UncheckedAccount<'info>,
    
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct SellTokens<'info> {
    #[account(
        mut,
        seeds = [b"bonding_curve", mint.key().as_ref()],
        bump = bonding_curve.bump,
    )]
    pub bonding_curve: Account<'info, BondingCurve>,
    
    #[account(mut)]
    pub mint: Account<'info, Mint>,
    
    #[account(
        mut,
        associated_token::mint = mint,
        associated_token::authority = bonding_curve,
    )]
    pub curve_token_account: Account<'info, TokenAccount>,
    
    #[account(
        mut,
        associated_token::mint = mint,
        associated_token::authority = seller,
    )]
    pub seller_token_account: Account<'info, TokenAccount>,
    
    #[account(mut)]
    pub seller: Signer<'info>,
    
    /// CHECK: Platform fee account
    #[account(mut)]
    pub platform_fee_account: UncheckedAccount<'info>,
    
    pub token_program: Program<'info, Token>,
}

// ============================================================================
// DATA STRUCTURES
// ============================================================================

#[account]
#[derive(InitSpace)]
pub struct AudioToken {
    pub authority: Pubkey,
    #[max_len(50)]
    pub name: String,
    #[max_len(10)]
    pub symbol: String,
    #[max_len(200)]
    pub audio_uri: String,
    pub mint: Pubkey,
    pub total_supply: u64,
    pub created_at: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct BondingCurve {
    pub mint: Pubkey,
    pub creator: Pubkey,
    pub sol_reserves: u64,
    pub token_reserves: u64,
    pub initial_price: u64,
    pub tokens_sold: u64,
    pub bump: u8,
}

// ============================================================================
// ERRORS
// ============================================================================

#[error_code]
pub enum ErrorCode {
    #[msg("Invalid amount")]
    InvalidAmount,
    #[msg("Insufficient tokens in curve")]
    InsufficientTokens,
    #[msg("Insufficient sold tokens")]
    InsufficientSoldTokens,
    #[msg("Math overflow")]
    MathOverFlow,
    #[msg("Insufficient liquidity")]
    InsufficientLiquidity,
}