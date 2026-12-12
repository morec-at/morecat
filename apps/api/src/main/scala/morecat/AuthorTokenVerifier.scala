package morecat

import com.auth0.jwk.{JwkException, JwkProviderBuilder}
import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import com.auth0.jwt.exceptions.JWTVerificationException
import java.net.URL
import java.security.interfaces.RSAPublicKey
import zio.{Task, ZIO}

private[morecat] object AuthorTokenVerifier:
  def fromJwks(
      url: URL,
      issuer: String,
      audience: String,
      author: String
  ): AuthorTokenVerifier =
    val provider = new JwkProviderBuilder(url).build()
    new AuthorTokenVerifier(token =>
      ZIO.attempt(JWT.decode(token)).flatMap { decoded =>
        // The unverified header only selects a key from the configured JWKS.
        Option(decoded.getKeyId).filterNot(_.isBlank) match
          case Some(keyId) =>
            ZIO.attemptBlocking(provider.get(keyId).getPublicKey).flatMap {
              case key: RSAPublicKey =>
                ZIO.attempt(verifier(key, issuer, audience, author).verify(decoded)).as(true)
              case _ => ZIO.succeed(false)
            }
          case None => ZIO.succeed(false)
      }
    )

  def fromPublicKey(
      key: RSAPublicKey,
      issuer: String,
      audience: String,
      author: String
  ): AuthorTokenVerifier =
    val jwtVerifier = verifier(key, issuer, audience, author)
    new AuthorTokenVerifier(token => ZIO.attempt(jwtVerifier.verify(token)).as(true))

  private def verifier(key: RSAPublicKey, issuer: String, audience: String, author: String) =
    JWT
      .require(Algorithm.RSA256(key))
      .withIssuer(issuer)
      .withAudience(audience)
      .withSubject(author)
      .ignoreIssuedAt()
      .withClaim("exp", (claim, _) => Option(claim.asInstant()).isDefined)
      .build()

private[morecat] final class AuthorTokenVerifier private (verifyToken: String => Task[Boolean]):
  def verify(token: String): Task[Boolean] =
    verifyToken(token).catchSome { case _: (JWTVerificationException | JwkException) =>
      ZIO.succeed(false)
    }
