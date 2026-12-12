package morecat

import com.auth0.jwk.{JwkException, JwkProviderBuilder}
import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import com.auth0.jwt.exceptions.JWTVerificationException
import com.auth0.jwt.interfaces.RSAKeyProvider
import java.net.URL
import java.security.interfaces.{RSAPrivateKey, RSAPublicKey}
import zio.{Task, ZIO}

private[morecat] object OperatorTokenVerifier:
  def fromJwks(
      url: URL,
      issuer: String,
      audience: String,
      operator: String
  ): OperatorTokenVerifier =
    val provider = new JwkProviderBuilder(url).build()
    val keys = new RSAKeyProvider:
      override def getPublicKeyById(keyId: String): RSAPublicKey =
        if keyId == null || keyId.isBlank then throw new JWTVerificationException("Missing key ID")
        provider.get(keyId).getPublicKey match
          case key: RSAPublicKey => key
          case _                 => throw new JWTVerificationException("Expected an RSA public key")

      override def getPrivateKey: RSAPrivateKey = null
      override def getPrivateKeyId: String = null

    new OperatorTokenVerifier(Algorithm.RSA256(keys), issuer, audience, operator)

private[morecat] final class OperatorTokenVerifier private (
    algorithm: Algorithm,
    issuer: String,
    audience: String,
    operator: String
):
  def this(publicKey: RSAPublicKey, issuer: String, audience: String, operator: String) =
    this(Algorithm.RSA256(publicKey, null), issuer, audience, operator)

  private val verifier = JWT
    .require(algorithm)
    .withIssuer(issuer)
    .withAudience(audience)
    .withSubject(operator)
    .ignoreIssuedAt()
    .withClaim("exp", (claim, _) => claim.asInstant() != null)
    .build()

  def verify(token: String): Task[Boolean] =
    ZIO.attemptBlocking(verifier.verify(token)).as(true).catchSome {
      case _: (JWTVerificationException | JwkException) => ZIO.succeed(false)
    }
