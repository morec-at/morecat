package morecat

import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import com.sun.net.httpserver.HttpServer
import java.net.{InetSocketAddress, URI}
import java.nio.charset.StandardCharsets.UTF_8
import java.security.KeyPairGenerator
import java.security.interfaces.{RSAPrivateKey, RSAPublicKey}
import java.time.Instant
import java.util.Base64
import java.util.concurrent.atomic.AtomicInteger
import zio.ZIO
import zio.http.*
import zio.test.*

object SessionRouteSuite extends ZIOSpecDefault:
  private val issuer = "https://example.auth0.com/"
  private val audience = "https://api.morecat.example"
  private val operator = "auth0|operator"
  private val keyId = "test-operator-key"
  private val jwksPath = "/.well-known/jwks.json"
  private lazy val keyPair =
    val generator = KeyPairGenerator.getInstance("RSA")
    generator.initialize(2048)
    generator.generateKeyPair()
  private lazy val publicKey = keyPair.getPublic.asInstanceOf[RSAPublicKey]
  private lazy val signing =
    Algorithm.RSA256(publicKey, keyPair.getPrivate.asInstanceOf[RSAPrivateKey])

  def spec =
    suite("GET /api/session")(
      test("without authorization returns HTTP 401") {
        Main.routes.run(Method.GET, Path.decode("/api/session")).map { response =>
          assertTrue(response.status == Status.Unauthorized)
        }
      },
      test("with the operator's signed access token returns HTTP 200") {
        requestWithToken(Some(Instant.now().plusSeconds(300))).map { response =>
          assertTrue(response.status == Status.Ok)
        }
      },
      test("with a signed token missing exp returns HTTP 401") {
        requestWithToken(None).map { response =>
          assertTrue(response.status == Status.Unauthorized)
        }
      },
      test("fetches the RSA key named by kid from the configured JWKS and returns HTTP 200") {
        val requests = new AtomicInteger()
        for
          server <- localJwks(requests)
          url = URI.create(s"http://127.0.0.1:${server.getAddress.getPort}$jwksPath").toURL
          verifier = OperatorTokenVerifier.fromJwks(url, issuer, audience, operator)
          routes = Main.routesWithTokenVerification(verifier.verify)
          token <- signedToken(Some(Instant.now().plusSeconds(300)))
          response <- routes.run(
            Method.GET,
            Path.decode("/api/session"),
            Headers("Authorization", s"Bearer $token")
          )
        yield assertTrue(response.status == Status.Ok, requests.get() == 1)
      },
      test("startup configuration connects session verification to the configured JWKS") {
        val requests = new AtomicInteger()
        for
          server <- localJwks(requests)
          _ <- TestSystem.putEnv("AUTH0_ISSUER", issuer)
          _ <- TestSystem.putEnv("AUTH0_AUDIENCE", audience)
          _ <- TestSystem.putEnv("AUTH0_OPERATOR_SUB", operator)
          _ <- TestSystem.putEnv(
            "AUTH0_JWKS_URL",
            s"http://127.0.0.1:${server.getAddress.getPort}$jwksPath"
          )
          routes <- Main.startupRoutes
          token <- signedToken(Some(Instant.now().plusSeconds(300)))
          response <- routes.run(
            Method.GET,
            Path.decode("/api/session"),
            Headers("Authorization", s"Bearer $token")
          )
        yield assertTrue(response.status == Status.Ok, requests.get() == 1)
      }
    )

  private def requestWithToken(expiresAt: Option[Instant]) =
    val verifier = new OperatorTokenVerifier(publicKey, issuer, audience, operator)
    val routes = Main.routesWithTokenVerification(verifier.verify)
    for
      token <- signedToken(expiresAt)
      response <- routes.run(
        Method.GET,
        Path.decode("/api/session"),
        Headers("Authorization", s"Bearer $token")
      )
    yield response

  private def signedToken(expiresAt: Option[Instant]) = ZIO.attempt {
    val claims = JWT
      .create()
      .withKeyId(keyId)
      .withIssuer(issuer)
      .withAudience(audience)
      .withSubject(operator)
    expiresAt.fold(claims)(claims.withExpiresAt).sign(signing)
  }

  private def localJwks(requests: AtomicInteger) =
    val encoder = Base64.getUrlEncoder().withoutPadding()
    val modulus = encoder.encodeToString(publicKey.getModulus.toByteArray.dropWhile(_ == 0))
    val exponent = encoder.encodeToString(publicKey.getPublicExponent.toByteArray)
    val json =
      s"""{"keys":[{"kid":"$keyId","kty":"RSA","alg":"RS256","use":"sig","n":"$modulus","e":"$exponent"}]}"""
    ZIO
      .acquireRelease(
        ZIO.attemptBlocking(
          HttpServer.create(
            new InetSocketAddress("127.0.0.1", 0),
            0
          )
        )
      )(server => ZIO.succeed(server.stop(0)))
      .tap { server =>
        ZIO.attempt {
          val _ = server.createContext(
            jwksPath,
            exchange =>
              try
                val _ = requests.incrementAndGet()
                exchange.getResponseHeaders.set("Content-Type", "application/json")
                val bytes = json.getBytes(UTF_8)
                exchange.sendResponseHeaders(200, bytes.length.toLong)
                exchange.getResponseBody.write(bytes)
              finally exchange.close()
          )
          server.start()
        }
      }
