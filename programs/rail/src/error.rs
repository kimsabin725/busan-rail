use anchor_lang::prelude::*;

#[error_code]
pub enum ErrorCode {
    #[msg("Only the SPC manager (issuer key) may do this")]
    NotIssuer,
    #[msg("Only the eligibility verifier may do this")]
    NotVerifier,
    #[msg("Only the SPC custodian may attest holdings")]
    NotCustodian,
    #[msg("Only the reporter may submit a report")]
    NotReporter,
    #[msg("Only the program's upgrade authority may initialize")]
    NotUpgradeAuthority,
    #[msg("Residents of this jurisdiction cannot be admitted")]
    BlockedJurisdiction,
    #[msg("This wallet has not been admitted as an eligible investor")]
    NotEligible,
    #[msg("Amount must be greater than zero and a multiple of the unit price")]
    BadAmount,
    #[msg("An offering is already open")]
    OfferingAlreadyOpen,
    #[msg("The offering is not open")]
    OfferingNotOpen,
    #[msg("The offering deadline has passed")]
    OfferingExpired,
    #[msg("The offering cannot be closed yet")]
    OfferingStillRunning,
    #[msg("The offering did not succeed")]
    OfferingNotSucceeded,
    #[msg("The offering did not fail")]
    OfferingNotFailed,
    #[msg("This subscription has already been settled")]
    AlreadySettled,
    #[msg("Issuance would exceed the holdings the custodian attested")]
    CapExceeded,
    #[msg("The attested holdings cannot be lower than the units already issued")]
    CapBelowIssued,
    #[msg("The holder limit has been reached")]
    TooManyHolders,
    #[msg("This holder would exceed the per-holder limit")]
    HolderLimitExceeded,
    #[msg("Not enough units")]
    InsufficientUnits,
    #[msg("A performance-linked asset needs the reporter's report for this period")]
    ReportRequired,
    #[msg("No units are outstanding")]
    NoUnits,
    #[msg("Nothing to claim")]
    NothingToClaim,
    #[msg("Withdrawal exceeds the proceeds of successful offerings")]
    ExceedsProceeds,
    #[msg("Account does not match the configuration")]
    ConfigMismatch,
    #[msg("Name is longer than 32 bytes")]
    NameTooLong,
    #[msg("Deadline must be in the future")]
    BadDeadline,
    #[msg("Arithmetic overflow")]
    Overflow,
    #[msg("Subscriptions cannot exceed the offering target")]
    Oversubscribed,
    #[msg("An offering may run for at most 90 days")]
    DeadlineTooFar,
    #[msg("The four role keys must be different")]
    RolesMustDiffer,
    #[msg("Only the subscriber may leave before the grace period ends")]
    RefundNotAllowed,
    #[msg("Sender and receiver must be different")]
    SameAccount,
    #[msg("Jurisdiction code is required")]
    BadJurisdiction,
    #[msg("Pledged units cannot be moved")]
    UnitsPledged,
    #[msg("Only the lender may do this")]
    NotLender,
    #[msg("The pledge is not due yet")]
    PledgeNotDue,
    #[msg("The lender must already hold units")]
    LenderMustHold,
    #[msg("A wallet with open loans must keep one unit")]
    LenderKeepsOne,
}
